import { readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import type { Rectangle } from 'electron'
import { app } from 'electron'

export type ThemeChoice = 'auto' | 'light' | 'dark'
export type WindowName = 'launcher' | 'local' | 'server'

export type SharedWith = { address: string; email: string }

type Remembered = {
  folders: readonly string[]
  servers: readonly string[]
  dataFolder: string | null
  theme: ThemeChoice
  windows: Partial<Record<WindowName, Rectangle>>
  shared: Readonly<Record<string, SharedWith>>
}

const MOST_FOLDERS = 50
const WINDOW_NAMES: readonly WindowName[] = ['launcher', 'local', 'server']

const file = (): string => path.join(app.getPath('userData'), 'desktop.json')

const texts = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((item) => typeof item === 'string') : []

export const themeChoice = (value: unknown): ThemeChoice =>
  value === 'light' || value === 'dark' ? value : 'auto'

function rectangle(value: unknown): Rectangle | null {
  if (typeof value !== 'object' || value === null) return null
  const { x, y, width, height } = value as Record<string, unknown>
  return [x, y, width, height].every(Number.isInteger)
    ? ({ x, y, width, height } as Rectangle)
    : null
}

function windowPlaces(value: unknown): Remembered['windows'] {
  if (typeof value !== 'object' || value === null) return {}
  const stored = value as Record<string, unknown>
  return Object.fromEntries(
    WINDOW_NAMES.flatMap((name) => {
      const place = rectangle(stored[name])
      return place === null ? [] : [[name, place]]
    }),
  )
}

function sharedSessions(value: unknown): Remembered['shared'] {
  if (typeof value !== 'object' || value === null) return {}
  return Object.fromEntries(
    Object.entries(value).flatMap(([id, account]) => {
      const { address, email } = (account ?? {}) as Partial<Record<keyof SharedWith, unknown>>
      return typeof address === 'string' && typeof email === 'string'
        ? [[id, { address, email }]]
        : []
    }),
  )
}

function stored(): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(readFileSync(file(), 'utf8'))
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {}
  } catch {
    return {}
  }
}

let known: Remembered | null = null

export function remembered(): Remembered {
  if (known === null) {
    const { folders, servers, dataFolder, theme, windows, shared } = stored()
    known = {
      folders: texts(folders),
      servers: texts(servers),
      dataFolder: typeof dataFolder === 'string' ? dataFolder : null,
      theme: themeChoice(theme),
      windows: windowPlaces(windows),
      shared: sharedSessions(shared),
    }
  }
  return known
}

export function remember(change: Partial<Remembered>): void {
  known = { ...remembered(), ...change }
  try {
    writeFileSync(file(), JSON.stringify(known), { mode: 0o600 })
  } catch {}
}

export function removeOldChatLists(): void {
  const folder = app.getPath('userData')
  for (const name of readdirSync(folder))
    if (name.startsWith('cloud-cache-')) rmSync(path.join(folder, name), { force: true })
}

export const without = (item: string, items: readonly string[]): string[] =>
  items.filter((other) => other !== item)

const firstOf = (item: string, items: readonly string[]): string[] => [
  item,
  ...without(item, items),
]

export const rememberFolder = (folder: string): void =>
  remember({ folders: firstOf(folder, remembered().folders).slice(0, MOST_FOLDERS) })

export const rememberServer = (origin: string): void =>
  remember({ servers: firstOf(origin, remembered().servers) })
