import { expect, type Page, test } from '@playwright/test'
import type { ElectronApp } from './desktop_helpers'
import { CODE, EMAIL } from './https_fixture'
import { connectTo, trustFixture, withRemoteApp } from './remote_app'

test.setTimeout(60_000)

async function windowFrom(app: ElectronApp, open: () => Promise<void>): Promise<Page> {
  const opened = app.waitForEvent('window')
  await open()
  const page = await opened
  await page.waitForLoadState('domcontentloaded')
  return page
}

async function signIn(page: Page): Promise<void> {
  await page.getByLabel('Email address').fill(EMAIL)
  await page.getByRole('button', { name: 'Send code' }).click()
  await page.getByLabel('Verification code').fill(CODE)
}

const projects = (page: Page) => page.getByRole('link', { name: 'Projects', exact: true })

test('a page opens an address outside only when the person acts', async () => {
  await withRemoteApp(async ({ app, launcher, fixture }) => {
    await trustFixture(app, fixture)
    const page = await windowFrom(app, () => connectTo(launcher, fixture.origin))
    await expect(page.getByLabel('Email address')).toBeVisible()
    await app.evaluate(({ shell }) => {
      const opened: string[] = []
      Object.assign(globalThis, { opened })
      Object.assign(shell, { openExternal: async (address: string) => void opened.push(address) })
    })
    const openedOutside = () =>
      app.evaluate(() => (globalThis as unknown as { opened: string[] }).opened)
    const showButton = (addresses: readonly string[]) =>
      page.evaluate((wanted) => {
        document.querySelector('#fixture-button')?.remove()
        const button = document.createElement('button')
        button.id = 'fixture-button'
        button.textContent = 'open'
        button.style.cssText = 'position:fixed;inset:0 auto auto 0;z-index:999'
        button.addEventListener('click', () => {
          for (const address of wanted) window.open(address)
        })
        document.body.append(button)
        button.click()
      }, addresses)
    const press = () => page.locator('#fixture-button').click()

    await showButton(['https://example.test/one', 'https://example.test/two'])
    await page.mouse.move(200, 200)
    expect(await openedOutside()).toEqual([])
    await press()
    await expect.poll(openedOutside).toEqual(['https://example.test/one'])
    await showButton(['file:///etc/hosts', 'https://name@example.test/', 'mailto:me@example.test'])
    await press()
    await expect.poll(openedOutside).toEqual(['https://example.test/one', 'mailto:me@example.test'])
    expect(app.windows()).toHaveLength(2)
  })
})

test('a server on the own computer needs no certificate', async () => {
  await withRemoteApp(async ({ app, launcher, fixture }) => {
    const page = await windowFrom(app, () => connectTo(launcher, fixture.plainOrigin))
    await signIn(page)
    await expect(projects(page)).toBeVisible()
  })
})
