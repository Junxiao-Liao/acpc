import type { Page } from '@playwright/test'

import { type DesktopState, openDesktopPage } from './desktopPage'
import { type HostedState, openHostedPage } from './hostedPage'
import { WORKS } from './samples/catalog'
import { SESSION_IDS } from './samples/desktop'
import { LONG_TITLE } from './samples/texts'

export type GalleryState = { name: string; open: (page: Page) => Promise<void> }

const press = (page: Page, name: string | RegExp) =>
  page
    .getByRole('button', { name, includeHidden: true })
    .first()
    .dispatchEvent('click', undefined, { timeout: 5000 })

const hosted = (
  name: string,
  prepare: (page: Page) => Promise<void> = async () => {},
  state: HostedState = {},
): GalleryState => ({
  name: `hosted-${name}`,
  open: async (page) => {
    await openHostedPage(page, state)
    await page.waitForLoadState('networkidle')
    await prepare(page)
  },
})

const desktop = (
  name: string,
  prepare: (page: Page) => Promise<void> = async () => {},
  state: DesktopState = {},
): GalleryState => ({
  name: `desktop-${name}`,
  open: async (page) => {
    await openDesktopPage(page, state)
    await page.waitForLoadState('networkidle')
    await prepare(page)
  },
})

const savedChat = (title: string) => async (page: Page) => {
  for (const group of await page.locator('.nav-group').all()) {
    const chats = group.getByRole('button', { name: 'Chats', includeHidden: true })
    if ((await chats.count()) > 0) await chats.first().dispatchEvent('click')
  }
  await press(page, title)
}

const openPhoneSidebar = async (page: Page) => {
  if ((page.viewportSize()?.width ?? 0) < 850) await page.locator('.nav-toggle').click()
}

const localSession = (id: string) => (page: Page) => press(page, `Saved session ${id}`)

const advanced = (name: string) => async (page: Page) => {
  const size = page.viewportSize()
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.getByText('Advanced setup').click()
  await page.getByRole('button', { name, exact: true }).click()
  if (size !== null) await page.setViewportSize(size)
}

export const GALLERY_STATES: GalleryState[] = [
  hosted('sign-in', undefined, { signedIn: false }),
  hosted(
    'sign-in-code',
    async (page) => {
      await page.getByLabel('Email address').fill('reader@example.test')
      await page.getByRole('button', { name: 'Send code' }).click()
      await page.getByLabel('Verification code').waitFor()
    },
    { signedIn: false },
  ),
  hosted('new-chat'),
  hosted('new-chat-empty', undefined, { empty: true }),
  hosted('catalog-error', undefined, { catalogFails: true }),
  hosted('sidebar', openPhoneSidebar),
  hosted('more-actions', async (page) => {
    await openPhoneSidebar(page)
    await page.getByText('More actions').first().click()
  }),
  hosted('project', (page) => press(page, /^Project settings/)),
  hosted('chat', savedChat(LONG_TITLE)),
  hosted('chat-failed', savedChat('Compare the two timetables')),
  hosted('chat-artifact', savedChat('A small page with the rows per run')),
  ...['running', 'approval', 'workers', 'question', 'offline'].map((name, index) =>
    hosted(`session-${name}`, (page) => press(page, new RegExp(WORKS[index].title))),
  ),
  desktop('new-session'),
  desktop('first-start', undefined, { noHarness: true, noSessions: true }),
  desktop('no-sessions', undefined, { noSessions: true }),
  desktop('host-error', undefined, { hostFails: true }),
  desktop('conversation', localSession(SESSION_IDS.repair)),
  desktop('running', localSession(SESSION_IDS.running)),
  desktop('approval', localSession(SESSION_IDS.approval)),
  desktop('workers', localSession(SESSION_IDS.workers)),
  desktop('question', localSession(SESSION_IDS.question)),
  desktop('failed', localSession(SESSION_IDS.failed)),
  desktop('harnesses', advanced('Harnesses')),
  desktop('tiers', advanced('Tiers')),
  desktop('models', advanced('Models')),
]
