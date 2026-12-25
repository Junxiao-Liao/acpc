import { existsSync } from 'node:fs'
import type { BrowserWindow } from 'electron'
import { app, dialog, ipcMain } from 'electron'

import { type MenuActions, showMenu } from './application_menu'
import { sweepCloudCacheTempFiles } from './cloud_cache_store'
import { registerLocalScheme } from './local/local_assets'
import { installLocalMode } from './local/local_mode'
import { firstOf, remember, remembered, without } from './remembered'
import { STRINGS } from './strings'
import { createLauncher } from './windows/launcher_window'
import { createServerWindows } from './windows/server_windows'
import { applyTheme } from './windows/window_frame'

const TEXT = STRINGS.launcher

registerLocalScheme()

let quitting = false
let readyToQuit = false
let opening = false

const otherWindow = (): BrowserWindow | null => localMode.window() ?? servers.window()

const launcher = createLauncher({
  mayClose: () => quitting || otherWindow() === null,
  onClosed: () => app.quit(),
})

const returnToLauncher = () => {
  if (!quitting && !opening && otherWindow() === null) launcher.show()
}

const servers = createServerWindows(returnToLauncher)
const localMode = installLocalMode({
  chooseFolder: (owner) => tell(chooseWorkspace(owner)),
  onClosed: returnToLauncher,
})

async function chosenFolder(owner: BrowserWindow | null, start?: string): Promise<string | null> {
  const options: Electron.OpenDialogOptions = {
    title: TEXT.openFolder,
    properties: ['openDirectory', 'createDirectory'],
    ...(start === undefined ? {} : { defaultPath: start }),
  }
  const { canceled, filePaths } = await (owner === null
    ? dialog.showOpenDialog(options)
    : dialog.showOpenDialog(owner, options))
  return canceled ? null : filePaths[0]
}

async function openWorkspace(workspace: string): Promise<string | null> {
  if (!existsSync(workspace)) {
    remember({ folders: without(workspace, remembered().folders) })
    return TEXT.folderGone
  }
  opening = true
  try {
    const problem = await localMode.open({ data: remembered().dataFolder, workspace })
    if (problem === null) {
      remember({ folders: firstOf(workspace, remembered().folders) })
      launcher.hide()
    }
    return problem
  } finally {
    opening = false
    returnToLauncher()
    showMenu(menuActions)
  }
}

async function chooseWorkspace(owner: BrowserWindow | null): Promise<string | null> {
  const folder = await chosenFolder(owner, remembered().folders[0])
  return folder === null ? null : openWorkspace(folder)
}

async function connect(address: unknown): Promise<string | null> {
  const problem = await servers.connect(address)
  if (problem === null) launcher.hide()
  showMenu(menuActions)
  return problem
}

const tell = (work: Promise<string | null>) => {
  void work
    .catch(() => STRINGS.localMode.openFailed)
    .then((problem) => {
      if (problem !== null) dialog.showErrorBox(app.name, problem)
    })
}

const menuActions: MenuActions = {
  hasLocalPage: () => localMode.window()?.isFocused() === true,
  send: localMode.command,
  chooseFolder: () => tell(chooseWorkspace(otherWindow())),
  openFolder: (folder) => tell(openWorkspace(folder)),
  askForServer: launcher.askForServer,
  connect: (address) => tell(connect(address)),
}

ipcMain.handle('launcher-recent', (event) => {
  if (launcher.windowFor(event) === null) return null
  const { folders, servers: addresses, dataFolder } = remembered()
  return { home: app.getPath('home'), folders, servers: addresses, dataFolder }
})

ipcMain.handle('launcher-open-folder', async (event, folder: unknown) => {
  const owner = launcher.windowFor(event)
  if (owner === null) return STRINGS.localMode.forbidden
  if (folder === undefined) return chooseWorkspace(owner)
  return typeof folder === 'string' && remembered().folders.includes(folder)
    ? openWorkspace(folder)
    : TEXT.folderGone
})

ipcMain.handle('launcher-connect', async (event, address: unknown) =>
  launcher.windowFor(event) === null ? STRINGS.localMode.forbidden : connect(address),
)

ipcMain.handle('launcher-forget', (event, item: unknown) => {
  if (launcher.windowFor(event) === null || typeof item !== 'string') return
  const { folders, servers: addresses } = remembered()
  remember({ folders: without(item, folders), servers: without(item, addresses) })
  showMenu(menuActions)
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
    sweepCloudCacheTempFiles()
    applyTheme(remembered().theme)
    showMenu(menuActions)
    await launcher.start()
  })
  .catch(() => {
    process.exitCode = 1
    app.quit()
  })
