import type { Page } from '@playwright/test'
import { expect } from '@playwright/test'
import { expectNoSidewaysScroll } from './support/pageChecks'
import { test } from './support/test'

const LOCAL_PAGE = 'http://localhost:4174/desktop-local.html'

type Candidate = {
  harness_id: string
  model_id: string | null
  effort: string | null
  intelligence: number
  note: string | null
}

function candidate(harness: string, intelligence = 5): Candidate {
  return { harness_id: harness, model_id: null, effort: null, intelligence, note: null }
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
    delegation_timeout_secs: 0,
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
      const known: Record<string, (...args: unknown[]) => unknown> = {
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
        watchCommands: () => () => {},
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

const saved = (page: Page) => page.getByText('Saved', { exact: true })

const model = (page: Page, name: string) => page.getByRole('button', { name: `${name} model` })

async function choose(page: Page, field: string, option: string) {
  await page.getByRole('combobox', { name: field, exact: true }).click()
  await page.getByRole('option', { name: option, exact: true }).click()
  await expect(page.getByRole('listbox')).toHaveCount(0)
}

async function chooseModel(page: Page, name: string, search: string) {
  await model(page, name).click()
  await page.getByLabel('Search models').fill(search)
  await page.getByLabel('Search models').press('Enter')
}

test('candidates, intelligence and limits are saved as they are changed', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await expect(page.getByRole('combobox', { name: 'Lead effort' })).toHaveText('Alpha High')
  await expect(page.getByRole('combobox', { name: 'Lead intelligence' })).toHaveCount(0)
  await expect(page.getByText('A subscription has a rate limit')).toBeVisible()

  await page.getByRole('button', { name: 'Add candidate to Workers' }).click()
  await chooseModel(page, 'Worker 2', 'alpha large')
  await choose(page, 'Worker 2 effort', 'Alpha Low')
  await choose(page, 'Worker 2 intelligence', '9/10')
  await choose(page, 'Worker 1 at once', '64')
  await expect(page.getByText('A subscription has a rate limit')).toHaveCount(0)
  await choose(page, 'Worker 2 at once', '1')
  await page.getByRole('radio', { name: 'Always' }).click()
  await expect(saved(page)).toBeVisible()

  await expect
    .poll(async () => (await saves(page)).at(-1)?.setup)
    .toEqual({
      ...tierSetup([
        candidate('beta'),
        {
          harness_id: 'alpha',
          model_id: 'alpha-large',
          effort: 'alpha-low',
          intelligence: 9,
          note: null,
        },
      ]),
      delegation_policy: 'coordinator',
      concurrency_limits: [
        { harness_id: 'beta', model_id: null, max_concurrent: 64 },
        { harness_id: 'alpha', model_id: 'alpha-large', max_concurrent: 1 },
      ],
    })
  const revisions = (await saves(page)).map(({ revision }) => revision)
  expect(revisions[0]).toBe('first')
  expect(new Set(revisions.slice(1))).toEqual(new Set(['saved']))
})

test('a note about a candidate is saved, changed and removed', async ({ page }) => {
  await openTiers(page, [candidate('beta'), candidate('alpha')])
  await expect(page.getByRole('textbox', { name: 'Lead note' })).toHaveCount(0)
  const note = page.getByRole('textbox', { name: 'Worker 2 note' })
  const savedNotes = async () =>
    (await saves(page)).at(-1)?.setup.worker_candidates.map((worker) => worker.note)
  await note.fill('  use for exploration ')
  await note.press('Enter')
  await expect.poll(savedNotes).toEqual([null, 'use for exploration'])
  await expect(note).toHaveValue('use for exploration')
  await note.fill('')
  await note.blur()
  await expect.poll(savedNotes).toEqual([null, null])
  await expectNoSidewaysScroll(page)
})

test('Tab reaches the fields of a candidate before the button that removes it', async ({
  page,
}) => {
  await openTiers(page, [candidate('beta'), candidate('alpha')])
  await page.getByRole('combobox', { name: 'Lead effort' }).focus()
  const reached: string[] = []
  for (let step = 0; step < 5; step += 1) {
    await page.keyboard.press('Tab')
    reached.push(
      await page.evaluate(() => document.activeElement?.getAttribute('aria-label') ?? ''),
    )
  }
  expect(reached.slice(1)).toEqual([
    'Worker 1 effort',
    'Worker 1 intelligence',
    'Worker 1 at once',
    'Remove Worker 1',
  ])
})

test('a model that is not in the list can be typed', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await model(page, 'Worker 1').click()
  await page.getByLabel('Search models').fill('beta-next')
  await page.getByRole('option', { name: 'Use “beta-next”' }).click()
  await expect(model(page, 'Worker 1')).toContainText('Beta Next')
  await expect
    .poll(async () => (await saves(page)).at(-1)?.setup.worker_candidates)
    .toEqual([{ ...candidate('beta'), model_id: 'beta-next' }])
})

test('a repeated candidate is marked and left out', async ({ page }) => {
  await openTiers(page, [candidate('beta'), candidate('alpha', 9)])
  await model(page, 'Worker 2').click()
  await page
    .getByRole('group', { name: 'Beta' })
    .getByRole('option', { name: 'Default model' })
    .click()
  await expect(page.getByText('Same as another, not used')).toBeVisible()
  await expect(saved(page)).toBeVisible()
  await expect
    .poll(() => saves(page))
    .toEqual([{ revision: 'first', setup: tierSetup([candidate('beta')]) }])
  await page.getByRole('button', { name: 'Remove Worker 2' }).click()
  await expect(page.getByText('Same as another, not used')).toHaveCount(0)
})

for (const [answer, tiers] of [
  ['Keep mine', '1 tier'],
  ['Use the other', '2 tiers'],
])
  test(`changes made elsewhere are not replaced without asking: ${answer}`, async ({ page }) => {
    await openTiers(page, [candidate('beta')], 1)
    await page.getByRole('radio', { name: '1 tier' }).click()
    await expect(page.getByRole('alert')).toContainText('Changed in another window')
    await expect(page.getByRole('radio', { name: '1 tier' })).toBeChecked()
    await page.getByRole('button', { name: answer }).click()
    await expect(page.getByRole('alert')).toHaveCount(0)
    await expect(page.getByRole('radio', { name: tiers })).toBeChecked()
    if (answer === 'Use the other') {
      expect(await saves(page)).toHaveLength(1)
      return
    }
    await expect(saved(page)).toBeVisible()
    const [refused, accepted] = await saves(page)
    expect([refused.revision, accepted.revision]).toEqual(['first', 'second'])
    expect(accepted.setup).toEqual({
      ...tierSetup([candidate('beta')]),
      tier_mode: 'solo',
      allow_automated_workers: false,
    })
  })

test('edits made while a save is running are saved after it', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await page.evaluate(() => {
    const local = window as unknown as LocalWindow
    local.heldSave = new Promise((resolve) => {
      local.finishSave = resolve
    })
  })
  await page.getByRole('radio', { name: 'Always' }).click()
  await expect(page.getByText('Saving')).toBeVisible()
  await chooseModel(page, 'Worker 1', 'beta large')
  await page.evaluate(() => (window as unknown as LocalWindow).finishSave?.())
  await expect(saved(page)).toBeVisible()
  await expect(model(page, 'Worker 1')).toContainText('beta large')
  await expect.poll(() => saves(page)).toHaveLength(2)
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
  await expect(model(page, 'Lead')).toContainText('Lead model: Default model · Alpha')
  await choose(page, 'Gone at once', 'No limit')
  await expect(saved(page)).toBeVisible()
  await expect(page.getByRole('combobox', { name: 'Gone at once' })).toHaveCount(0)
  expect((await saves(page))[0].setup).toEqual({
    ...tierSetup([candidate('beta')]),
    lead_effort: null,
  })
})

test('a task has no time limit until one is set and again when it is emptied', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  const time = page.getByLabel('Time per task')
  await expect(time).toHaveValue('')
  await expect(time).toHaveAttribute('placeholder', 'No limit')
  await time.fill('90')
  await time.press('Enter')
  await expect(saved(page)).toBeVisible()
  await time.fill('')
  await time.blur()
  await expect.poll(async () => (await saves(page)).length).toBe(2)
  const limits = (await saves(page)).map((save) => save.setup.delegation_timeout_secs)
  expect(limits).toEqual([90, 0])
})

test('a half-typed value stays when the page changes to its phone layout', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 })
  await openTiers(page, [candidate('beta')])
  const time = page.getByLabel('Time per task')
  await time.fill('90')
  await page.setViewportSize({ width: 700, height: 1024 })
  await expect(page.getByRole('link', { name: 'Settings', exact: true })).toBeVisible()
  await expect(time).toHaveValue('90')
  await expect(time).toBeFocused()
})

test('the fields of a candidate stand in columns and fit a phone', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await openTiers(page, [candidate('beta'), candidate('alpha', 9)])
  const boxOf = async (locator: ReturnType<Page['getByRole']>) => {
    const box = await locator.boundingBox()
    if (box === null) throw new Error('a field is not shown')
    return { ...box, middle: box.y + box.height / 2, right: box.x + box.width }
  }
  const field = (name: string) => page.getByRole('combobox', { name, exact: true })
  await expect(async () => {
    const remove = await boxOf(page.getByRole('button', { name: 'Remove Worker 1' }))
    for (const name of ['effort', 'intelligence', 'at once']) {
      const box = await boxOf(field(`Worker 1 ${name}`))
      expect(Math.abs(box.middle - remove.middle)).toBeLessThan(3)
      expect(Math.abs(box.x - (await boxOf(field(`Worker 2 ${name}`))).x)).toBeLessThan(1)
    }
  }).toPass()

  await page.setViewportSize({ width: 390, height: 844 })
  await expect(async () => {
    const intelligence = await boxOf(field('Worker 1 intelligence'))
    expect(intelligence.y).toBeGreaterThan((await boxOf(model(page, 'Worker 1'))).y)
    expect((await boxOf(field('Worker 1 at once'))).right).toBeLessThanOrEqual(390)
  }).toPass()
  await expectNoSidewaysScroll(page)
})

test('a saved default model does not hide later changes', async ({ page }) => {
  await openTiers(page, [candidate('beta')])
  await page.getByRole('link', { name: 'Models' }).click()
  const field = page.getByRole('button', { name: 'Default model of Alpha' })
  await expect(field).toContainText('Alpha Changed Elsewhere')
  await field.click()
  await page.getByRole('option', { name: 'alpha large' }).click()
  await expect(saved(page)).toBeVisible()
  await expect(field).toContainText('alpha large')
})
