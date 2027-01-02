import fs from 'node:fs'
import path from 'node:path'

import { expect, type Page, test } from '@playwright/test'
import { type ElectronApp, nextWindow, untilClosed } from './desktop_helpers'
import { ECHO } from './echo_session'
import { withLocalApp } from './local_app'

const WIDTH = 1010
const QUITTING_WIDTH = 1090

type Bar = { left: number; right: number; width: number; draggable: boolean }

const barsOf = (page: Page): Promise<Bar[]> =>
  page.evaluate(() =>
    [...document.querySelectorAll('.window-bar')].map((bar) => {
      const style = getComputedStyle(bar)
      const { left, right, width } = bar.getBoundingClientRect()
      return {
        left: left + Number.parseFloat(style.paddingLeft),
        right: right - Number.parseFloat(style.paddingRight),
        width,
        draggable: style.getPropertyValue('-webkit-app-region') === 'drag',
      }
    }),
  )

const freeArea = (page: Page) =>
  page.evaluate(() => {
    const overlay = (
      navigator as Navigator & {
        windowControlsOverlay: { visible: boolean; getTitlebarAreaRect: () => DOMRect }
      }
    ).windowControlsOverlay
    const { left, right } = overlay.getTitlebarAreaRect()
    return { shown: overlay.visible, left, right }
  })

async function resizeTo(app: ElectronApp, page: Page, width: number) {
  await app.evaluate(({ BrowserWindow }, wanted) => {
    BrowserWindow.getAllWindows()
      .find((window) => window.isVisible())
      ?.setSize(wanted, 700)
  }, width)
  await expect.poll(() => page.evaluate(() => window.innerWidth)).toBe(width)
}

test('the page draws its own bar, follows the menu and remembers its window', async () => {
  await withLocalApp(
    () => ECHO,
    async ({ app, launcher, local, root }) => {
      await expect(async () => {
        const area = await freeArea(local)
        expect(area.shown).toBe(true)
        const bars = await barsOf(local)
        expect(bars.length).toBeGreaterThan(1)
        for (const bar of bars) {
          expect(bar.draggable).toBe(true)
          expect(bar.left).toBeGreaterThanOrEqual(area.left)
          expect(bar.right).toBeLessThanOrEqual(area.right)
        }
      }).toPass()

      const choose = (file: string, label: string) =>
        app.evaluate(
          ({ BrowserWindow, Menu }, [menu, item]) => {
            const window = BrowserWindow.getAllWindows().find((other) => other.isVisible())
            window?.focus()
            Menu.getApplicationMenu()
              ?.items.find((entry) => entry.label === menu)
              ?.submenu?.items.find((entry) => entry.label === item)
              ?.click(undefined, window, window?.webContents)
          },
          [file, label] as const,
        )
      await choose('File', 'Settings')
      await expect(local.getByRole('heading', { name: 'Settings', level: 1 })).toBeVisible()
      await choose('View', 'Search')
      await expect(local.getByRole('dialog', { name: 'Search' })).toBeVisible()
      await local.keyboard.press('Escape')
      await choose('View', 'Show or Hide Sidebar')
      await expect(local.getByRole('button', { name: 'Open sidebar' })).toBeVisible()
      await choose('View', 'Show or Hide Sidebar')
      await choose('File', 'New Session')
      await expect(local.getByLabel('Message')).toBeVisible()

      await local.getByRole('button', { name: /^Account/ }).click()
      await local.getByRole('menuitem', { name: 'Appearance' }).click()
      await local.getByRole('menuitemradio', { name: 'Dark' }).click()
      const remembered = () =>
        JSON.parse(fs.readFileSync(path.join(root, 'electron-data', 'desktop.json'), 'utf8')) as {
          theme: string
          folders: string[]
          windows: { local?: { width: number } }
        }
      await expect(() => expect(remembered().theme).toBe('dark')).toPass()
      await expect
        .poll(() => app.evaluate(({ nativeTheme }) => nativeTheme.shouldUseDarkColors))
        .toBe(true)

      await resizeTo(app, local, WIDTH)
      await app.evaluate(({ BrowserWindow }) =>
        BrowserWindow.getAllWindows()
          .find((window) => window.isVisible())
          ?.close(),
      )
      await expect(() => expect(remembered().windows.local?.width).toBe(WIDTH)).toPass()
      expect(remembered().folders).toEqual([path.join(root, 'workspace')])

      const opened = nextWindow(app)
      await launcher.getByRole('button', { name: 'workspace', exact: true }).click()
      const again = await opened
      await expect(again.getByLabel('Message')).toBeVisible()
      await expect.poll(() => again.evaluate(() => window.innerWidth)).toBe(WIDTH)
      await resizeTo(app, again, QUITTING_WIDTH)
      const ended = untilClosed(app)
      await app.evaluate(({ app: electron }) => {
        setImmediate(() => electron.quit())
      })
      await ended
      expect(remembered().windows.local?.width).toBe(QUITTING_WIDTH)
    },
  )
})
