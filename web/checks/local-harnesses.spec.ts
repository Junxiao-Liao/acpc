import type { Page } from '@playwright/test'
import { expect, test } from '@playwright/test'

import { expectNoSidewaysScroll } from './support/pageChecks'

const LOCAL_PAGE = 'http://localhost:4174/desktop-local.html'

type SavedHarness = { command: string; args: string[]; env: Record<string, string> }

type LocalWindow = {
  saved: Record<string, SavedHarness>
  probed: string[]
  signedIn?: boolean
}

const harness = (id: string, installed = true) => ({
  id,
  command: id,
  args: [],
  env: {},
  login: { command: id, args: ['login'] },
  consumer_subscription: id === 'beta',
  default_model: null,
  installed,
  models: [{ id: `${id}-large`, name: `${id} large` }],
})

const agent = (id: string, name: string, resolution: unknown) => ({
  id,
  name,
  version: '1.0.0',
  description: `${name} writes code`,
  repository: null,
  website: 'https://example.test/guide',
  resolution,
})

const AGENTS = [
  agent('gamma', 'Gamma', { kind: 'local_binary', command: 'gamma', args: ['acp'] }),
  agent('delta', 'Delta', {
    kind: 'package_runner',
    runner: 'npx',
    package: '@example/delta',
    command: 'npx',
    args: ['-y', '@example/delta'],
    runner_available: false,
  }),
  agent('epsilon', 'Epsilon', {
    kind: 'unavailable',
    expected_binary: 'epsilon',
    suggested_args: ['--acp'],
  }),
]

async function openHarnesses(page: Page, ids: string[], address = '#/settings/harnesses') {
  await page.addInitScript(
    ({ stored, agents }) => {
      const ok = (data: unknown) => Promise.resolve({ status: 200, data })
      const local = window as unknown as LocalWindow
      Object.assign(window, { saved: {}, probed: [] })
      const harnesses = [...stored] as Array<Record<string, unknown>>
      const known: Record<string, (...args: never[]) => unknown> = {
        harnesses: () => ok([...harnesses]),
        settings: () => ok({ tier_mode: 'solo', lead_harness: null, theme: 'light' }),
        registryCatalog: () => ok({ synced_at_ms: null, agents: [] }),
        syncRegistry: () => ok({ synced_at_ms: Date.now(), agents }),
        saveHarness: (id: string, input: SavedHarness) => {
          local.saved[id] = input
          const at = harnesses.findIndex((item) => item.id === id)
          const next = { ...input, id, installed: true, models: [] }
          harnesses.splice(at < 0 ? harnesses.length : at, at < 0 ? 0 : 1, next)
          return ok(null)
        },
        deleteHarness: (id: string) => {
          harnesses.splice(
            harnesses.findIndex((item) => item.id === id),
            1,
          )
          return ok(null)
        },
        watchCommands: () => () => {},
        probeHarness: (input: SavedHarness) => {
          local.probed.push(input.command)
          if (input.command === 'silent')
            return ok({ ok: false, error: 'The process ended at once' })
          const signIn = input.command === 'beta' && local.signedIn !== true
          return ok({ ok: true, summary: '', models: [], sign_in_required: signIn })
        },
        startLogin: () =>
          ok({
            attempt_id: 'one',
            status: { state: 'awaiting_user', url: 'https://example.test/device', message: 'Go' },
          }),
        pollLogin: () => {
          local.signedIn = true
          return ok({ attempt_id: 'one', status: { state: 'succeeded', message: 'Done' } })
        },
      }
      Object.assign(window, {
        acpcLocal: new Proxy(known, {
          get: (target, name) => target[String(name)] ?? (() => ok([])),
        }),
      })
    },
    { stored: ids.map((id) => harness(id, id !== 'absent')), agents: AGENTS },
  )
  await page.goto(`${LOCAL_PAGE}${address}`)
}

const row = (page: Page, name: string) =>
  page.getByRole('region', { name: 'Harnesses' }).getByRole('listitem').filter({ hasText: name })

const savedHarness = (page: Page, id: string) =>
  page.evaluate((name) => (window as unknown as LocalWindow).saved[name], id)

test('every harness says how it is and offers the next step', async ({ page }) => {
  await openHarnesses(page, ['alpha', 'beta', 'absent'])
  await expect(row(page, 'alpha')).toContainText('Ready')
  await expect(row(page, 'alpha')).toContainText('1 model')
  await expect(row(page, 'beta')).toContainText('Subscription')
  await expect(row(page, 'absent')).toContainText('Not installed')
  expect(await page.evaluate(() => (window as unknown as LocalWindow).probed)).toEqual([
    'alpha',
    'beta',
  ])

  await row(page, 'beta').getByRole('button', { name: 'Sign in' }).click()
  const signIn = page.getByRole('dialog', { name: 'Sign in to beta' })
  await expect(signIn.getByRole('link', { name: 'Open sign-in page' })).toHaveAttribute(
    'href',
    'https://example.test/device',
  )
  await expect(signIn).toHaveCount(0)
  await expect(row(page, 'beta')).toContainText('Ready')

  await page.setViewportSize({ width: 390, height: 844 })
  await expectNoSidewaysScroll(page)
})

test('a harness is added from the registry and removed after a question', async ({ page }) => {
  await openHarnesses(page, ['alpha'])
  const add = page.getByRole('button', { name: 'Add harness' })
  await add.click()
  const dialog = page.getByRole('dialog', { name: 'Add harness' })
  await dialog.getByLabel('Search agents').fill('gam')
  await expect(dialog.getByRole('listitem')).toHaveCount(1)
  await dialog.getByRole('button', { name: 'Add Gamma' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(row(page, 'gamma')).toContainText('Ready')
  expect(await savedHarness(page, 'gamma')).toMatchObject({ command: 'gamma', args: ['acp'] })

  await add.click()
  await dialog.getByRole('button', { name: 'Add Delta' }).click()
  const consent = page.getByRole('dialog', { name: 'Add Delta' })
  await expect(consent).toContainText('npx -y @example/delta')
  await expect(consent).toContainText('npx is not installed on this computer.')
  expect(await savedHarness(page, 'delta')).toBeUndefined()
  await consent.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(row(page, 'delta')).toBeVisible()

  await row(page, 'delta').getByRole('button', { name: 'More for delta' }).click()
  await page.getByRole('menuitem', { name: 'Remove' }).click()
  await page
    .getByRole('dialog', { name: 'Remove delta?' })
    .getByRole('button', { name: 'Remove' })
    .click()
  await expect(row(page, 'delta')).toHaveCount(0)
})

test('an own command is tried before it is saved', async ({ page }) => {
  await openHarnesses(page, ['alpha'])
  await page.getByRole('button', { name: 'Add harness' }).click()
  const dialog = page.getByRole('dialog', { name: 'Add harness' })
  await dialog.getByRole('button', { name: 'Use your own command' }).click()
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(dialog.getByText('Enter a command.')).toBeVisible()
  await dialog.getByLabel('Command').fill('silent')
  await dialog.getByRole('button', { name: 'More options' }).click()
  await dialog.getByLabel('Environment').fill('KEY')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(dialog.getByText('“KEY” is not NAME=value.')).toBeVisible()
  await dialog.getByLabel('Environment').fill('KEY=1')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(dialog.getByRole('alert')).toContainText('The process ended at once')
  expect(await savedHarness(page, 'silent')).toBeUndefined()
  await dialog.getByRole('button', { name: 'Save anyway' }).click()
  await expect(dialog).toHaveCount(0)
  expect(await savedHarness(page, 'silent')).toMatchObject({
    command: 'silent',
    env: { KEY: '1' },
  })
  await expect(row(page, 'silent')).toContainText('Does not start')
})

test('the first start leads from a found agent to the first message', async ({ page }) => {
  await openHarnesses(page, [], '#/')
  await expect(page.getByRole('heading', { name: 'Choose a coding agent' })).toBeVisible()
  await page.getByRole('button', { name: 'Use Gamma' }).click()
  await expect(page.getByLabel('Message')).toBeFocused()
  expect(await savedHarness(page, 'gamma')).toMatchObject({ command: 'gamma', args: ['acp'] })
})
