import type { Page } from '@playwright/test'

import { type DesktopState, openDesktopPage } from './desktopPage'
import { type HostedState, openHostedPage } from './hostedPage'
import { type LauncherState, openLauncherPage } from './launcherPage'
import { nothing, type Prepare } from './pageSteps'

export type GalleryState = { name: string; open: (page: Page) => Promise<void> }

export const hosted = (
  name: string,
  address = '#/',
  prepare: Prepare = nothing,
  state: HostedState = {},
): GalleryState => ({
  name: `hosted-${name}`,
  open: async (page) => {
    await openHostedPage(page, state, `/${address}`)
    await page.waitForLoadState('networkidle')
    await prepare(page)
  },
})

export const desktop = (
  name: string,
  address = '#/',
  prepare: Prepare = nothing,
  state: DesktopState = {},
): GalleryState => ({
  name: `desktop-${name}`,
  open: async (page) => {
    await openDesktopPage(page, state, address)
    await page.waitForLoadState('networkidle')
    await prepare(page)
  },
})

export const launcher = (
  name: string,
  prepare: Prepare = nothing,
  state: LauncherState = {},
): GalleryState => ({
  name: `launcher${name}`,
  open: async (page) => {
    await openLauncherPage(page, state)
    await prepare(page)
  },
})

export const chat = (id: string) => `#/chat/${id}`
export const session = (id: string) => `#/session/${id}`
