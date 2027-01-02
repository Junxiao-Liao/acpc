import { expect, type Page } from '@playwright/test'
import { openDesktopPage, REMOTE_ADDRESS } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { WORK_IDS } from '../../gallery/samples/catalog'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { test } from '../../support/test'

const NAME = 'reader'
const PASSWORD = 'a long password'

type SharingWindow = {
  acpcLocal: Record<string, unknown>
  sharingCalls: unknown[][]
  sharingChanged: (status: unknown) => void
}

async function openSharedSession(page: Page) {
  await openDesktopPage(page, {}, '#/sessions')
  await page.evaluate(
    (sample) => {
      const sharing = window as unknown as SharingWindow
      sharing.sharingCalls = []
      sharing.acpcLocal.watchBridge = (_id: string, changed: (status: unknown) => void) => {
        sharing.sharingChanged = changed
        return () => {}
      }
      const account = { ...sample, hasToken: false }
      sharing.acpcLocal.remoteAccount = () => Promise.resolve({ ...account })
      for (const name of ['signInRemote', 'bridgeConnect', 'bridgeDisconnect'])
        sharing.acpcLocal[name] = (...values: unknown[]) => {
          sharing.sharingCalls.push([name, ...values])
          if (name === 'signInRemote') account.hasToken = true
          return Promise.resolve({ ok: true })
        }
    },
    { address: REMOTE_ADDRESS, name: NAME },
  )
  await page.evaluate((id) => {
    location.hash = `#/session/${id}`
  }, SESSION_IDS.repair)
  return {
    calls: () => page.evaluate(() => (window as unknown as SharingWindow).sharingCalls),
    becomes: async (state: string | null) => {
      await page.waitForFunction(
        () => (window as unknown as SharingWindow).sharingChanged !== undefined,
      )
      await page.evaluate(
        ([next, address]) =>
          (window as unknown as SharingWindow).sharingChanged(
            next === null ? null : { state: next, address },
          ),
        [state, REMOTE_ADDRESS],
      )
    },
  }
}

test('a session is shared after a sign-in, shows its state and can be stopped', async ({
  page,
}) => {
  const host = await openSharedSession(page)
  const open = page.getByRole('button', { name: 'Remote control', exact: true })
  await open.click()
  const dialog = page.getByRole('dialog', { name: 'Remote control' })
  await expect(dialog.getByLabel('Web address')).toHaveValue(REMOTE_ADDRESS)
  await expect(dialog.getByLabel('Name')).toHaveValue(NAME)
  await dialog.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await dialog.getByRole('button', { name: 'Sign in' }).click()
  await expect(dialog).toHaveCount(0)
  await expect.poll(host.calls).toEqual([
    ['signInRemote', REMOTE_ADDRESS, NAME, PASSWORD],
    ['bridgeConnect', SESSION_IDS.repair, 'codex'],
  ])

  await host.becomes('on')
  await page.getByRole('button', { name: 'Remote control on' }).click()
  await expect(page.getByRole('link', { name: 'acpc.example.com' })).toHaveAttribute(
    'href',
    `${REMOTE_ADDRESS}/#/session/${SESSION_IDS.repair}`,
  )
  await host.becomes('reconnecting')
  await expect(page.getByRole('button', { name: 'Reconnecting' })).toBeVisible()
  await page.getByRole('button', { name: 'Stop remote control' }).click()
  await expect
    .poll(async () => (await host.calls()).at(-1))
    .toEqual(['bridgeDisconnect', SESSION_IDS.repair])
  await host.becomes(null)
  await expect(page.getByRole('button', { name: 'Remote control', exact: true })).toBeVisible()

  await open.click()
  await expect.poll(async () => (await host.calls()).length).toBe(4)
  await expect(dialog).toHaveCount(0)
  expect((await host.calls()).at(-1)).toEqual(['bridgeConnect', SESSION_IDS.repair, 'codex'])
})

test('sharing that the server ended says why when it is opened again', async ({ page }) => {
  const host = await openSharedSession(page)
  await expect(page.getByRole('button', { name: 'Remote control', exact: true })).toBeVisible()
  await host.becomes('refused')
  await page.getByRole('button', { name: 'Remote control stopped' }).click()
  await expect(page.getByText('Sign in again to go on.')).toBeVisible()
})

test('the sessions page puts what needs an answer first and offline computers last', async ({
  page,
}) => {
  await openHostedPage(page, {}, '/#/sessions')
  const rows = page.getByRole('main').getByRole('listitem')
  await expect(rows).toHaveCount(7)
  await expect(rows.first()).toContainText('Waiting for you')
  await expect(rows.nth(2)).toContainText('Working')
  await expect(rows.last()).toContainText('Offline')
  await expect(rows.last()).toContainText('reading-laptop')
  await page.getByRole('searchbox', { name: 'Search sessions' }).fill('desk-pc')
  await expect(rows).toHaveCount(2)
  await rows.filter({ hasText: 'Split the parser work' }).getByRole('link').click()
  await expect(page).toHaveURL(new RegExp(WORK_IDS.workers))
})

test('the changes of a session open beside it and close back to their button', async ({ page }) => {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.changed}`)
  const button = page.getByRole('button', { name: /^Changes/ })
  await button.click()
  const panel = page.getByRole('complementary', { name: 'Changes' })
  await expect(panel.getByText('import/stations.rs')).toBeVisible()
  await expect(panel.getByText('let code = code.trim();')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(panel).toHaveCount(0)
  await expect(button).toBeFocused()
})
