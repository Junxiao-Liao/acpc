import { expect, type Locator, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { openLauncherPage } from '../../gallery/launcherPage'
import { CHAT_IDS, PROJECTS, WORK_IDS } from '../../gallery/samples/catalog'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { test } from '../../support/test'

type DialogCase = {
  name: string
  open: (page: Page) => Promise<void>
  first: (dialog: Locator) => Locator
}

const pressOn = async (target: Locator) => {
  await target.focus()
  await target.press('Enter')
}

const byButton = (name: string) => (page: Page) => pressOn(page.getByRole('button', { name }))

const byMenu = (trigger: (page: Page) => Locator, item: string | RegExp) => async (page: Page) => {
  await pressOn(trigger(page))
  await pressOn(page.getByRole('menuitem', { name: item }))
}

const titleMenu = (page: Page) => page.getByRole('heading', { level: 1 }).getByRole('button')
const moreFor = (title: string) => (page: Page) =>
  page.getByRole('button', { name: `More for ${title}` })

const field = (name: string) => (dialog: Locator) => dialog.getByLabel(name, { exact: true })
const cancel = (dialog: Locator) => dialog.getByRole('button', { name: 'Cancel' })

const HOSTED: Array<DialogCase & { address: string }> = [
  {
    name: 'Delete “Compare the two timetables”?',
    address: '#/',
    open: byMenu(moreFor('Compare the two timetables'), 'Delete chat'),
    first: cancel,
  },
  {
    name: 'Delete “A small page with the rows per run”?',
    address: `#/chat/${CHAT_IDS.artifact}`,
    open: byMenu(titleMenu, 'Delete chat'),
    first: cancel,
  },
  {
    name: 'Change harness',
    address: `#/session/${WORK_IDS.running}`,
    open: byMenu(titleMenu, 'Change harness'),
    first: field('Harness'),
  },
  {
    name: 'New project',
    address: '#/projects',
    open: byButton('New project'),
    first: field('Name'),
  },
  {
    name: 'Delete “Nightly import”?',
    address: `#/project/${PROJECTS[0].id}`,
    open: byMenu(titleMenu, 'Delete project'),
    first: cancel,
  },
  {
    name: 'Add file',
    address: `#/project/${PROJECTS[0].id}`,
    open: byButton('Add file'),
    first: field('Name'),
  },
]

const DESKTOP: Array<DialogCase & { address: string }> = [
  {
    name: 'Add harness',
    address: '#/settings/harnesses',
    open: byButton('Add harness'),
    first: (dialog) => dialog.getByRole('searchbox'),
  },
  {
    name: 'Remove Codex?',
    address: '#/settings/harnesses',
    open: byMenu(moreFor('Codex'), 'Remove'),
    first: cancel,
  },
  {
    name: 'Remote control',
    address: `#/session/${SESSION_IDS.repair}`,
    open: byButton('Remote control'),
    first: (dialog) => dialog.getByRole('textbox').first(),
  },
]

async function expectOneEscape(page: Page, { name, open, first }: DialogCase) {
  await open(page)
  const dialog = page.getByRole('dialog', { name }).or(page.getByRole('alertdialog', { name }))
  await expect(dialog).toBeVisible()
  await expect(first(dialog)).toBeFocused()
  await expect(page.getByText('Close', { exact: true })).toHaveCount(0)
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
}

for (const dialog of HOSTED)
  test(`${dialog.name} starts at its first control and closes with one Escape`, async ({
    page,
  }) => {
    await openHostedPage(page, {}, `/${dialog.address}`)
    await expectOneEscape(page, dialog)
  })

for (const dialog of DESKTOP)
  test(`${dialog.name} starts at its first control and closes with one Escape on the desktop`, async ({
    page,
  }) => {
    await openDesktopPage(page, { newServer: true }, dialog.address)
    await expectOneEscape(page, dialog)
  })

test('connecting starts at the address and closes with one Escape', async ({ page }) => {
  await openLauncherPage(page, {})
  await expectOneEscape(page, {
    name: 'Connect to a server',
    open: byButton('Connect to a server'),
    first: field('Web address'),
  })
})

test('one Escape closes a dialog while a tooltip in it is open', async ({ page }) => {
  await openHostedPage(page, {}, '/#/projects')
  await byButton('New project')(page)
  const dialog = page.getByRole('dialog', { name: 'New project' })
  await expect(field('Name')(dialog)).toBeFocused()
  await page.keyboard.press('Shift+Tab')
  await expect(dialog.getByRole('button', { name: 'Close' })).toBeFocused()
  await expect(page.getByText('Close', { exact: true })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'New project' })).toBeFocused()
})
