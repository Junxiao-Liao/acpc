import type { Page } from '@playwright/test'

export const LAUNCHER_PAGE = 'http://localhost:4174/desktop-launcher.html'

export type LauncherState = { nothingRecent?: boolean; fails?: boolean }

const RECENT = {
  home: '/home/reader',
  folders: ['/home/reader/work/orders', '/home/reader/import', '/srv/www/timetable'],
  servers: ['https://acpc.example.com'],
  dataFolder: null as string | null,
}

export async function openLauncherPage(page: Page, state: LauncherState = {}) {
  await page.addInitScript(
    ({ recent, fails }) => {
      const calls: unknown[][] = []
      const asked = (name: string, answer: string | null) => (value?: unknown) => {
        calls.push([name, value])
        return Promise.resolve(answer)
      }
      const shown = { ...recent }
      Object.assign(window, {
        launcherCalls: calls,
        acpcLauncher: {
          recent: () => Promise.resolve({ ...shown }),
          openFolder: asked('openFolder', fails ? 'This folder no longer exists.' : null),
          connect: asked('connect', fails ? 'Enter an https address without a path.' : null),
          forget: (item: string) => {
            shown.folders = shown.folders.filter((folder) => folder !== item)
            shown.servers = shown.servers.filter((address) => address !== item)
            return Promise.resolve()
          },
          chooseDataFolder: () => {
            shown.dataFolder = '/srv/acpc'
            return Promise.resolve()
          },
          shareData: () => {
            shown.dataFolder = null
            return Promise.resolve()
          },
          watchShown: () => () => {},
          watchServerQuestion: () => () => {},
        },
      })
    },
    {
      recent: state.nothingRecent === true ? { ...RECENT, folders: [], servers: [] } : RECENT,
      fails: state.fails === true,
    },
  )
  await page.goto(LAUNCHER_PAGE)
  await page.getByRole('heading', { level: 1 }).waitFor()
}
