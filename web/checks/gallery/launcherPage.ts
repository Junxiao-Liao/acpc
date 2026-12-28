import type { Page } from '@playwright/test'

export const LAUNCHER_PAGE = 'http://localhost:4174/desktop-launcher.html'

export type LauncherState = {
  nothingRecent?: boolean
  manyRecent?: boolean
  fails?: boolean
  waits?: boolean
}

const RECENT = {
  folders: ['/home/reader/work/orders', '/home/reader/import', '/srv/www/import'],
  servers: ['https://acpc.example.com'],
  dataFolder: null as string | null,
}

const MANY = {
  ...RECENT,
  folders: Array.from({ length: 50 }, (_, index) => `/home/reader/work/project-${index + 1}`),
}

const recentIn = ({ nothingRecent, manyRecent }: LauncherState) =>
  nothingRecent === true ? { ...RECENT, folders: [], servers: [] } : manyRecent ? MANY : RECENT

export async function openLauncherPage(page: Page, state: LauncherState = {}) {
  await page.addInitScript(
    ({ recent, fails, waits }) => {
      const calls: unknown[][] = []
      const waiting: Array<() => void> = []
      const asked =
        <T>(name: string, answer: T | null) =>
        (value?: unknown) => {
          calls.push([name, value])
          return new Promise<T | null>((resolve) => {
            if (waits) waiting.push(() => resolve(answer))
            else resolve(answer)
          })
        }
      const notOpened = {
        text: 'This folder did not open.',
        detail: 'database is newer than this version of acpc',
      }
      const shown = { ...recent }
      Object.assign(window, {
        launcherCalls: calls,
        answerFirst: () => waiting.shift()?.(),
        acpcLauncher: {
          recent: () => Promise.resolve({ ...shown }),
          openFolder: asked('openFolder', fails ? notOpened : null),
          connect: asked('connect', fails ? 'Enter a web address such as acpc.example.com.' : null),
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
      recent: recentIn(state),
      fails: state.fails === true,
      waits: state.waits === true,
    },
  )
  await page.goto(LAUNCHER_PAGE)
  await page.getByRole('heading', { level: 1 }).waitFor()
}
