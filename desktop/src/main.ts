import { existsSync } from 'node:fs'
import type { BaseWindow } from 'electron'
import { app, dialog, ipcMain, nativeTheme } from 'electron'

import { type MenuActions, showMenu } from './application_menu'
import { registerLocalScheme } from './local/local_assets'
import { installLocalMode } from './local/local_mode'
import { type OpenProblem, problemText } from './local/open_folders'
import { firstOf, remember, remembered, removeOldChatLists, without } from './remembered'
import { STRINGS } from './strings'
import { createLauncher } from './windows/launcher_window'
import { createServerWindows } from './windows/server_windows'
import { applyTheme } from './windows/window_frame'

const TEXT = STRINGS.launcher

app.setMaxListeners(0)
nativeTheme.setMaxListeners(0)
registerLocalScheme()

let quitting = false
let readyToQuit = false
let choosing = false
const openings = { running: 0, failed: false }

const nothingElseOpen = () => localMode.windows().length + servers.windows().length === 0

const launcher = createLauncher({
  mayClose: () => quitting || nothingElseOpen(),
  onHidden: () => {
    localMode.cancel()
    servers.cancel()
  },
  onClosed: () => app.quit(),
})

const returnToLauncher = () => {
  if (!quitting && nothingElseOpen()) launcher.show()
}

const servers = createServerWindows(returnToLauncher)
const localMode = installLocalMode({
  chooseFolder: (owner) => tell(chooseWorkspace(owner)),
  openFolder: (folder, data, sessionId) => openWorkspace(folder, data, sessionId),
  onClosed: returnToLauncher,
})

async function chosenFolder(owner: BaseWindow | undefined, start?: string): Promise<string | null> {
  if (choosing) return null
  choosing = true
  const options: Electron.OpenDialogOptions = {
    title: TEXT.openFolder,
    properties: ['openDirectory', 'createDirectory'],
    ...(start === undefined ? {} : { defaultPath: start }),
  }
  try {
    const { canceled, filePaths } = await (owner === undefined
      ? dialog.showOpenDialog(options)
      : dialog.showOpenDialog(owner, options))
    return canceled ? null : filePaths[0]
  } finally {
    choosing = false
  }
}

async function whileOpening<T>(work: () => Promise<T | null>): Promise<T | null> {
  if (openings.running === 0) openings.failed = false
  openings.running += 1
  let problem: T | null | undefined
  try {
    problem = await work()
    return problem
  } finally {
    openings.running -= 1
    openings.failed ||= problem !== null
    if (openings.running === 0 && !openings.failed && !nothingElseOpen()) launcher.hide()
    showMenu(menuActions)
  }
}

const openWorkspace = (
  workspace: string,
  data = remembered().dataFolder,
  sessionId?: string,
): Promise<OpenProblem | null> =>
  whileOpening(async () => {
    if (!existsSync(workspace)) return { text: TEXT.folderGone }
    const outcome = await localMode.open({ data, workspace }, sessionId)
    if (outcome === 'opened') remember({ folders: firstOf(workspace, remembered().folders) })
    return typeof outcome === 'string' ? null : outcome
  })

async function chooseWorkspace(owner: BaseWindow | undefined): Promise<OpenProblem | null> {
  const folder = await chosenFolder(owner, remembered().folders[0])
  return folder === null ? null : openWorkspace(folder)
}

const connect = (address: unknown): Promise<string | null> =>
  whileOpening(() => servers.connect(address))

const tell = (work: Promise<OpenProblem | null>) => {
  void work
    .catch((): OpenProblem => ({ text: STRINGS.localMode.openFailed }))
    .then((problem) => {
      if (problem !== null) dialog.showErrorBox(app.name, problemText(problem))
    })
}

const menuActions: MenuActions = {
  hasLocalPage: () => localMode.windows().some((window) => window.isFocused()),
  send: localMode.command,
  chooseFolder: (owner) => tell(chooseWorkspace(owner)),
  openFolder: (folder) => tell(openWorkspace(folder)),
  askForServer: launcher.askForServer,
  connect: (address) => tell(connect(address).then((text) => (text === null ? null : { text }))),
}

ipcMain.handle('launcher-recent', (event) => {
  if (launcher.windowFor(event) === null) return null
  const { folders, servers: addresses, dataFolder } = remembered()
  return { folders, servers: addresses, dataFolder }
})

ipcMain.handle('launcher-open-folder', async (event, folder: unknown) => {
  const owner = launcher.windowFor(event)
  if (owner === null) return { text: STRINGS.localMode.forbidden }
  if (folder === undefined) return chooseWorkspace(owner)
  return typeof folder === 'string' && remembered().folders.includes(folder)
    ? openWorkspace(folder)
    : { text: TEXT.folderGone }
})

ipcMain.handle('launcher-connect', async (event, address: unknown) =>
  launcher.windowFor(event) === null ? STRINGS.localMode.forbidden : connect(address),
)

ipcMain.handle('launcher-forget', async (event, item: unknown) => {
  if (launcher.windowFor(event) === null || typeof item !== 'string') return
  const { folders, servers: addresses } = remembered()
  remember({ folders: without(item, folders), servers: without(item, addresses) })
  showMenu(menuActions)
  if (addresses.includes(item)) await servers.forget(item)
})

ipcMain.handle('launcher-choose-data-folder', async (event) => {
  const owner = launcher.windowFor(event)
  if (owner === null) return
  const folder = await chosenFolder(owner)
  if (folder !== null) remember({ dataFolder: folder })
})

ipcMain.handle('launcher-use-shared-data', (event) => {
  if (launcher.windowFor(event) !== null) remember({ dataFolder: null })
})

app.on('before-quit', (event) => {
  if (readyToQuit) return
  event.preventDefault()
  if (quitting) return
  quitting = true
  void localMode.close().finally(() => {
    readyToQuit = true
    app.quit()
  })
})
app.on('window-all-closed', () => app.quit())
app.on('browser-window-focus', () => showMenu(menuActions))
app.on('browser-window-blur', () => showMenu(menuActions))

app
  .whenReady()
  .then(async () => {
    removeOldChatLists()
    applyTheme(remembered().theme)
    showMenu(menuActions)
    await launcher.start()
  })
  .catch(() => {
    process.exitCode = 1
    app.quit()
  })
