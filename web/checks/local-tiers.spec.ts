import type { Page } from '@playwright/test'
import { expect, test } from '@playwright/test'

const LOCAL_PAGE = 'http://localhost:4174/desktop-local.html'

type Candidate = {
  harness_id: string
  model_id: string | null
  effort: string | null
  intelligence: number
}

function candidate(harness: string, intelligence = 5): Candidate {
  return { harness_id: harness, model_id: null, effort: null, intelligence }
}

function harness(id: string, consumer: boolean) {
  const level = (value: string) => ({ value, name: value, description: null, group: null })
  return {
    id,
    command: id,
    args: [],
    env: {},
    login: null,
    consumer_subscription: consumer,
    default_model: null,
    models: [{ id: `${id}-large`, name: `${id} large`, description: null }],
    effort_options: [level(`${id}-low`), level(`${id}-high`)],
    model_effort_options: {},
  }
}

function tierSetup(workers: Candidate[]) {
  return {
    tier_mode: 'two_tier',
    lead_harness: 'alpha',
    lead_model: null,
    lead_effort: 'alpha-high',
    middle_candidates: [],
    worker_candidates: workers,
    concurrency_limits: [],
    delegation_policy: 'flexible',
    delegation_timeout_secs: 600,
    delegation_include_session_brief: true,
    allow_automated_workers: true,
  }
}

async function openTiers(page: Page, workers: Candidate[], refusedSaves = 0) {
  await page.addInitScript(
    ({ harnesses, setup, refused }) => {
      const ok = (data: unknown) => Promise.resolve({ status: 200, data })
      const stored = { setup, revision: 'first' }
      const saves: unknown[] = []
      const known: Record<string, (...args: unknown[]) => Promise<unknown>> = {
        harnesses: () => ok(harnesses),
        settings: () => ok({ ...stored.setup, theme: 'light' }),
        tierSetup: () => ok({ ...stored }),
        saveTierSetup: (next, revision) => {
          saves.push({ setup: next, revision })
          if (saves.length <= refused) {
            stored.revision = 'second'
            return Promise.resolve({ status: 409, data: null, error: 'changed' })
          }
          stored.setup = next as typeof setup
          stored.revision = 'saved'
          return ok({ ...stored })
        },
      }
      Object.assign(window, {
        tierSaves: saves,
        acpcLocal: new Proxy(known, {
          get: (target, name) => target[String(name)] ?? (() => ok([])),
        }),
      })
    },
    {
      harnesses: [harness('alpha', false), harness('beta', true)],
      setup: tierSetup(workers),
      refused: refusedSaves,
    },
  )
  await page.goto(LOCAL_PAGE)
  await page.getByText('Advanced setup').click()
  await page.getByRole('button', { name: 'Tiers', exact: true }).click()
  await expect(page.getByRole('region', { name: 'Tiers' })).toBeVisible()
}

function saves(page: Page) {
  return page.evaluate(
    () =>
      (window as unknown as { tierSaves: Array<{ setup: unknown; revision: string }> }).tierSaves,
  )
}

test('candidates, intelligence and limits are saved together', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await expect(page.getByLabel('Lead effort')).toHaveValue('alpha-high')
  await expect(page.getByLabel(/intelligence/)).toHaveCount(0)

  await page.getByRole('button', { name: 'Add worker candidate' }).click()
  await page.getByLabel('Worker 2 model').fill('alpha-large')
  await page.getByLabel('Worker 2 effort').selectOption('alpha-low')
  await page.getByLabel('Worker 2 intelligence').selectOption('9')
  await expect(page.getByText('consumer subscription')).toBeVisible()
  await page.getByRole('combobox', { name: 'beta', exact: true }).selectOption('2')
  await expect(page.getByText('consumer subscription')).toHaveCount(0)
  await page.getByRole('combobox', { name: 'alpha/alpha-large' }).selectOption('1')
  await page.getByLabel('Delegation').selectOption('coordinator')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Saved.')).toBeVisible()

  expect(await saves(page)).toEqual([
    {
      revision: 'first',
      setup: {
        ...tierSetup([
          candidate('beta'),
          {
            harness_id: 'alpha',
            model_id: 'alpha-large',
            effort: 'alpha-low',
            intelligence: 9,
          },
        ]),
        delegation_policy: 'coordinator',
        concurrency_limits: [
          { harness_id: 'beta', model_id: null, max_concurrent: 2 },
          { harness_id: 'alpha', model_id: 'alpha-large', max_concurrent: 1 },
        ],
      },
    },
  ])
})

test('a repeated candidate is marked and left out', async ({ page }) => {
  await openTiers(page, [candidate('beta'), candidate('alpha', 9)])
  await page.getByLabel('Worker 2 harness').selectOption('beta')
  await expect(page.getByText('Same as another, not saved')).toBeVisible()
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Saved.')).toBeVisible()
  await expect(page.getByText('Same as another, not saved')).toHaveCount(0)
  expect(await saves(page)).toEqual([{ revision: 'first', setup: tierSetup([candidate('beta')]) }])
})

test('changes made elsewhere are not replaced without telling', async ({ page }) => {
  await openTiers(page, [candidate('beta')], 1)
  await page.getByRole('button', { name: '1-tier', exact: true }).click()
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Changed elsewhere in the meantime.')).toBeVisible()
  await expect(page.getByRole('button', { name: '1-tier', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  )
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Saved.')).toBeVisible()
  const [refused, accepted] = await saves(page)
  expect([refused.revision, accepted.revision]).toEqual(['first', 'second'])
  expect(accepted.setup).toEqual({
    ...tierSetup([candidate('beta')]),
    tier_mode: 'solo',
    allow_automated_workers: false,
  })
})
