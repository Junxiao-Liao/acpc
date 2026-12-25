import type { Page } from '@playwright/test'
import { expect, test } from '@playwright/test'

import { expectNoSidewaysScroll } from './support/pageChecks'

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
    default_model: null as string | null,
    models: [{ id: `${id}-large`, name: `${id} large`, description: null }],
    effort_options: [level(`${id}-low`), level(`${id}-high`)],
    model_effort_options: {},
  }
}

function tierSetup(workers: Candidate[]) {
  return {
    tier_mode: 'two_tier',
    lead_harness: 'alpha',
    lead_model: null as string | null,
    lead_effort: 'alpha-high' as string | null,
    middle_candidates: [],
    worker_candidates: workers,
    concurrency_limits: [] as Array<{
      harness_id: string
      model_id: string | null
      max_concurrent: number
    }>,
    delegation_policy: 'flexible',
    delegation_timeout_secs: 600,
    delegation_include_session_brief: true,
    allow_automated_workers: true,
  }
}

type StoredSetup = ReturnType<typeof tierSetup>

type LocalWindow = {
  tierSaves: Array<{ setup: StoredSetup; revision: string }>
  heldSave?: Promise<void>
  finishSave?: () => void
}

async function openSetup(page: Page, setup: StoredSetup, refusedSaves = 0) {
  await page.addInitScript(
    ({ harnesses, setup, refused }) => {
      const ok = (data: unknown) => Promise.resolve({ status: 200, data })
      const stored = { setup, revision: 'first' }
      const saves: unknown[] = []
      const changeDefaultModel = (id: string, model: string | null) => {
        for (const harness of harnesses) if (harness.id === id) harness.default_model = model
      }
      const known: Record<string, (...args: unknown[]) => Promise<unknown>> = {
        harnesses: () => ok(harnesses),
        registryCatalog: () => ok({ synced_at_ms: null, agents: [] }),
        settings: () => ok({ ...stored.setup, theme: 'light' }),
        tierSetup: () => ok({ ...stored }),
        saveTierSetup: async (next, revision) => {
          await (window as unknown as LocalWindow).heldSave
          saves.push({ setup: next, revision })
          if (saves.length <= refused) {
            stored.revision = 'second'
            return { status: 409, data: null, error: 'changed' }
          }
          stored.setup = next as typeof setup
          stored.revision = 'saved'
          return ok({ ...stored })
        },
        saveHarness: (id, config) => {
          const model = (config as { default_model: string | null }).default_model
          changeDefaultModel(String(id), model)
          return ok(null)
        },
        probeHarness: (_, id) => {
          changeDefaultModel(String(id), `${id}-changed-elsewhere`)
          return ok({ ok: true, models: [] })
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
      setup,
      refused: refusedSaves,
    },
  )
  await page.goto(`${LOCAL_PAGE}#/settings/tiers`)
  await expect(page.getByRole('region', { name: 'Tiers' })).toBeVisible()
}

function openTiers(page: Page, workers: Candidate[], refusedSaves = 0) {
  return openSetup(page, tierSetup(workers), refusedSaves)
}

function saves(page: Page) {
  return page.evaluate(() => (window as unknown as LocalWindow).tierSaves)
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
  await expect(page.getByRole('alert')).toContainText('Changed elsewhere in the meantime.')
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

test('edits made while a save is running are kept', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await page.evaluate(() => {
    const local = window as unknown as LocalWindow
    local.heldSave = new Promise((resolve) => {
      local.finishSave = resolve
    })
  })
  await page.getByLabel('Delegation').selectOption('coordinator')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await page.getByLabel('Worker model').fill('beta-large')
  await page.evaluate(() => (window as unknown as LocalWindow).finishSave?.())
  await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeEnabled()
  await expect(page.getByLabel('Worker model')).toHaveValue('beta-large')
  await expect(page.getByText('Saved.')).toHaveCount(0)
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Saved.')).toBeVisible()
  const [first, second] = await saves(page)
  expect(first.setup).toEqual({
    ...tierSetup([candidate('beta')]),
    delegation_policy: 'coordinator',
  })
  expect([first.revision, second.revision]).toEqual(['first', 'saved'])
  expect(second.setup).toEqual({
    ...tierSetup([{ ...candidate('beta'), model_id: 'beta-large' }]),
    delegation_policy: 'coordinator',
  })
})

test('a harness that is gone leaves neither its model nor a hidden limit behind', async ({
  page,
}) => {
  await openSetup(page, {
    ...tierSetup([candidate('beta')]),
    lead_harness: 'gone',
    lead_model: 'gone-large',
    lead_effort: 'gone-high',
    concurrency_limits: [{ harness_id: 'gone', model_id: null, max_concurrent: 2 }],
  })
  await expect(page.getByLabel('Lead harness')).toHaveValue('alpha')
  await expect(page.getByLabel('Lead model')).toHaveValue('')
  await page.getByRole('combobox', { name: 'gone', exact: true }).selectOption('0')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Saved.')).toBeVisible()
  expect((await saves(page))[0].setup).toEqual({
    ...tierSetup([candidate('beta')]),
    lead_effort: null,
  })
})

test('an emptied task timeout keeps the last valid one', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await page.getByLabel('Task timeout (s)').fill('90')
  await page.getByLabel('Task timeout (s)').fill('')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  expect(await saves(page)).toEqual([])
  await page.getByRole('button', { name: '1-tier', exact: true }).click()
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Saved.')).toBeVisible()
  expect((await saves(page))[0].setup.delegation_timeout_secs).toBe(90)
})

test('a row of the tier panel keeps its fields and its button together', async ({ page }) => {
  await openTiers(page, [candidate('beta'), candidate('alpha', 9)])
  const boxOf = async (label: string) => {
    const box = await page.getByLabel(label, { exact: true }).boundingBox()
    if (box === null) throw new Error(`${label} is not shown`)
    return { ...box, middle: box.y + box.height / 2, right: box.x + box.width }
  }
  const remove = await boxOf('Remove Worker 1')
  for (const field of ['harness', 'model', 'effort', 'intelligence']) {
    const box = await boxOf(`Worker 1 ${field}`)
    expect(Math.abs(box.middle - remove.middle)).toBeLessThan(3)
    expect(Math.abs(box.x - (await boxOf(`Worker 2 ${field}`)).x)).toBeLessThan(1)
  }

  await page.setViewportSize({ width: 390, height: 844 })
  await expect
    .poll(async () => {
      const small = await boxOf('Remove Worker 1')
      return Math.abs((await boxOf('Worker 1 intelligence')).middle - small.middle)
    })
    .toBeLessThan(3)
  expect((await boxOf('Remove Worker 1')).right).toBeLessThanOrEqual(390)
})

test('the harness list fits a phone', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await page.getByRole('link', { name: 'Harnesses' }).click()
  const row = page
    .getByRole('region', { name: 'Harnesses' })
    .getByRole('listitem')
    .filter({ hasText: 'beta' })
  await expect(row).toContainText('1 model')
  await expect(row).toContainText('Consumer subscription')
  await expect(row.getByRole('button', { name: 'Test' })).toBeVisible()
  await page.setViewportSize({ width: 390, height: 844 })
  await expectNoSidewaysScroll(page)
})

test('a saved default model does not hide later changes', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await page.getByRole('link', { name: 'Models' }).click()
  const model = page.getByLabel('Default model of alpha')
  await model.fill('alpha-large')
  await page.getByRole('button', { name: 'Save', exact: true }).first().click()
  await expect(page.getByText('alpha: saved')).toBeVisible()
  await expect(model).toHaveValue('alpha-large')
  await page.getByRole('button', { name: 'Load models' }).first().click()
  await expect(model).toHaveValue('alpha-changed-elsewhere')
})
