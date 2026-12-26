import { realpathSync } from 'node:fs'
import type { BaseWindow, BrowserWindow, IpcMainInvokeEvent, Session } from 'electron'
import { session } from 'electron'

import type { LocalBridges } from '../remote_control/bridges'
import { STRINGS } from '../strings'
import { allowCopyAndSave } from '../windows/page_permissions'
import { LOCAL_PAGE, ORIGIN, serveLocalAssets } from './local_assets'
import type { Sidecar, SidecarPaths } from './local_sidecar'
import { launchSidecar } from './local_sidecar'
import { createLocalWindow } from './local_window'

export type OpenProblem = { text: string; detail?: string }

export const problemText = ({ text, detail }: OpenProblem): string =>
  detail === undefined ? text : `${text}\n${detail}`

export type OpenOutcome = 'opened' | 'cancelled' | OpenProblem

export type LocalEntry = {
  window: BrowserWindow
  sidecar: Sidecar
  paths: SidecarPaths
  streams: Map<string, () => void>
  bridges: LocalBridges
}

type Folder = {
  starting: AbortController
  entry: LocalEntry | null
  shown: boolean
  stopped: Promise<void> | null
}

type OpenFoldersOptions = {
  bridgesOf: (window: BrowserWindow) => LocalBridges
  onClosed: () => void
}

const newFolder = (): Folder => ({
  starting: new AbortController(),
  entry: null,
  shown: false,
  stopped: null,
})

const withoutHash = (address: string): string => address.split('#', 1)[0]

const pageOf = (sessionId: string | undefined): string =>
  sessionId === undefined ? LOCAL_PAGE : `${LOCAL_PAGE}#/session/${sessionId}`

async function showAt({ window }: LocalEntry, sessionId: string | undefined): Promise<void> {
  const page = pageOf(sessionId)
  if (sessionId !== undefined && window.webContents.getURL() !== page) await window.loadURL(page)
  window.show()
}

const isOpen = ({ window }: LocalEntry): boolean => !window.isDestroyed()

function openProblem(error: unknown): OpenProblem {
  const detail = error instanceof Error ? error.message : ''
  return { text: STRINGS.localMode.openFailed, ...(detail === '' ? {} : { detail }) }
}

function createPageSession(): () => Session {
  let pages: Session | null = null
  return () => {
    if (pages === null) {
      pages = session.fromPartition('persist:acpc-local', { cache: false })
      serveLocalAssets(pages)
      allowCopyAndSave(pages, ORIGIN)
    }
    return pages
  }
}

function comesFromPageOf({ window }: LocalEntry, event: IpcMainInvokeEvent): boolean {
  const { webContents } = window
  return (
    event.sender === webContents &&
    event.senderFrame !== null &&
    event.senderFrame === webContents.mainFrame &&
    withoutHash(event.senderFrame.url) === LOCAL_PAGE
  )
}

export function createOpenFolders({ bridgesOf, onClosed }: OpenFoldersOptions) {
  const folders = new Map<string, { folder: Folder; opened: Promise<OpenOutcome> }>()
  const pageSession = createPageSession()
  let closing = false

  const entries = (wanted: (folder: Folder) => boolean = () => true): LocalEntry[] =>
    [...folders.values()]
      .filter(({ folder }) => wanted(folder))
      .flatMap(({ folder: { entry } }) => (entry === null || !isOpen(entry) ? [] : [entry]))

  const addWindow = (folder: Folder, paths: SidecarPaths, sidecar: Sidecar): BrowserWindow => {
    const window = createLocalWindow(pageSession(), entries().at(-1)?.window)
    const entry = { window, sidecar, paths, streams: new Map(), bridges: bridgesOf(window) }
    folder.entry = entry
    window.once('closed', () => {
      for (const stop of entry.streams.values()) stop()
      entry.streams.clear()
      entry.bridges.closeAll()
      folder.stopped = sidecar.close()
      onClosed()
    })
    return window
  }

  const launch = async (
    folder: Folder,
    paths: SidecarPaths,
    sessionId: string | undefined,
  ): Promise<OpenOutcome> => {
    const { signal } = folder.starting
    try {
      const sidecar = await launchSidecar(paths, signal)
      const window = addWindow(folder, paths, sidecar)
      await window.loadURL(pageOf(sessionId))
      signal.throwIfAborted()
      folder.shown = true
      window.show()
      return 'opened'
    } catch (error) {
      if (folder.entry !== null && isOpen(folder.entry)) folder.entry.window.destroy()
      await folder.stopped
      return signal.aborted ? 'cancelled' : openProblem(error)
    }
  }

  const open = async (
    { workspace, data }: SidecarPaths,
    sessionId?: string,
  ): Promise<OpenOutcome> => {
    if (closing) return 'cancelled'
    const paths = { workspace: realpathSync(workspace), data }
    const key = JSON.stringify([paths.workspace, data])
    const known = folders.get(key)
    if (known !== undefined && known.folder.stopped === null) {
      const outcome = await known.opened
      const { entry } = known.folder
      if (outcome === 'opened' && entry !== null && isOpen(entry)) await showAt(entry, sessionId)
      return outcome
    }
    const folder = newFolder()
    const opened = Promise.resolve(known?.folder.stopped).then(() =>
      launch(folder, paths, sessionId),
    )
    folders.delete(key)
    folders.set(key, { folder, opened })
    const outcome = await opened
    if (outcome !== 'opened' && folders.get(key)?.folder === folder) folders.delete(key)
    return outcome
  }

  const cancel = () => {
    for (const { folder } of folders.values()) if (!folder.shown) folder.starting.abort()
    for (const { window } of entries(({ shown }) => !shown)) window.destroy()
  }

  return {
    open,
    cancel,
    windows: () => entries(({ shown }) => shown).map(({ window }) => window),
    entryOf: (window: BaseWindow | undefined) => entries().find((entry) => entry.window === window),
    entryFor: (event: IpcMainInvokeEvent): LocalEntry | null =>
      entries().find((entry) => comesFromPageOf(entry, event)) ?? null,
    close: async () => {
      closing = true
      cancel()
      const all = [...folders.values()]
      for (const { window } of entries()) window.destroy()
      await Promise.allSettled(all.flatMap(({ folder, opened }) => [opened, folder.stopped]))
    },
  }
}
