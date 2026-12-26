import { expect, type Page, test } from '@playwright/test'
import { ECHO } from './echo_session'
import { withLocalApp } from './local_app'

test.setTimeout(90_000)

type Refusal = { status: number; error: string }

const saveAs = (local: Page, name: string): Promise<Refusal> =>
  local.evaluate((id) => {
    const { acpcLocal } = window as unknown as {
      acpcLocal: { saveHarness: (id: string, harness: unknown) => Promise<Refusal> }
    }
    return acpcLocal.saveHarness(id, { command: 'codex-acp', args: [], env: {} })
  }, name)

test('a name that no harness can have is explained and never leaves its place in the address', async () => {
  await withLocalApp(
    () => ECHO,
    async ({ local }) => {
      await local.evaluate(() => {
        location.hash = '#/settings/harnesses'
      })
      await local.getByRole('button', { name: 'Add harness' }).click()
      const dialog = local.getByRole('dialog')
      await dialog.getByRole('button', { name: 'Use your own command' }).click()
      await dialog.getByLabel('Command').fill('no-such-command')
      await dialog.getByLabel('Name').fill('My Agent')
      await dialog.getByRole('button', { name: 'Add', exact: true }).click()
      await dialog.getByRole('button', { name: 'Save anyway' }).click()
      await expect(
        local.getByText(/may only contain letters, digits, '\.', '_' or '-'/),
      ).toBeVisible()
      await expect(dialog.getByLabel('Name')).toHaveValue('My Agent')

      const explained = await saveAs(local, '../settings?x#y')
      expect(explained.status).toBe(400)
      expect(explained.error).toContain('may only contain letters')
      for (const name of ['', '.', '..', ' codex', '\ud800', 'a'.repeat(1001)])
        expect(await saveAs(local, name)).toMatchObject({
          status: 400,
          error: 'acpc did not understand this request.',
        })
    },
  )
})
