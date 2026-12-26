import path from 'node:path'
import type { BaseWindow, MenuItemConstructorOptions } from 'electron'
import { app, Menu, shell } from 'electron'

import type { LocalCommand } from './local/local_mode'
import { remembered } from './remembered'
import { STRINGS } from './strings'

const TEXT = STRINGS.menu
const IS_MAC = process.platform === 'darwin'
const HOMEPAGE = 'https://github.com/Junxiao-Liao/acpc'

export type MenuActions = {
  hasLocalPage: () => boolean
  send: (command: LocalCommand, window: BaseWindow | undefined) => void
  chooseFolder: (owner: BaseWindow | undefined) => void
  openFolder: (folder: string) => void
  askForServer: () => void
  connect: (address: string) => void
}

const line: MenuItemConstructorOptions = { type: 'separator' }

function recentItems(actions: MenuActions): MenuItemConstructorOptions[] {
  const { folders, servers } = remembered()
  return [
    ...folders.map((folder) => ({
      label: path.basename(folder) || folder,
      sublabel: folder,
      click: () => actions.openFolder(folder),
    })),
    ...(folders.length > 0 && servers.length > 0 ? [line] : []),
    ...servers.map((address) => ({
      label: new URL(address).host,
      click: () => actions.connect(address),
    })),
  ]
}

function template(actions: MenuActions): MenuItemConstructorOptions[] {
  const inPage = (
    label: string,
    accelerator: string,
    command: LocalCommand,
  ): MenuItemConstructorOptions => ({
    label,
    accelerator,
    enabled: actions.hasLocalPage(),
    click: (_item, window) => actions.send(command, window),
  })
  const recent = recentItems(actions)
  const settings = inPage(TEXT.settings, 'CommandOrControl+,', 'settings')
  const about: MenuItemConstructorOptions = { role: 'about', label: TEXT.about }
  return [
    ...(IS_MAC
      ? [
          {
            label: app.name,
            submenu: [
              about,
              line,
              settings,
              line,
              { role: 'hide' },
              { role: 'hideOthers' },
              { role: 'unhide' },
              line,
              { role: 'quit' },
            ],
          } satisfies MenuItemConstructorOptions,
        ]
      : []),
    {
      label: TEXT.file,
      submenu: [
        inPage(TEXT.newSession, 'CommandOrControl+N', 'new-session'),
        line,
        {
          label: TEXT.openFolder,
          accelerator: 'CommandOrControl+O',
          click: (_item, window) => actions.chooseFolder(window),
        },
        { label: TEXT.openRecent, enabled: recent.length > 0, submenu: recent },
        { label: TEXT.connect, click: actions.askForServer },
        line,
        ...(IS_MAC ? [] : [settings, line]),
        { role: 'close' },
        ...(IS_MAC ? [] : [{ role: 'quit' } satisfies MenuItemConstructorOptions]),
      ],
    },
    { role: 'editMenu' },
    {
      label: TEXT.view,
      submenu: [
        inPage(TEXT.search, 'CommandOrControl+K', 'search'),
        inPage(TEXT.sidebar, 'CommandOrControl+B', 'sidebar'),
        line,
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        line,
        { role: 'reload' },
        { role: 'togglefullscreen' },
      ],
    },
    { role: 'windowMenu' },
    {
      role: 'help',
      submenu: [
        { label: TEXT.homepage, click: () => void shell.openExternal(HOMEPAGE) },
        ...(IS_MAC ? [] : [about]),
      ],
    },
  ]
}

export function showMenu(actions: MenuActions): void {
  Menu.setApplicationMenu(Menu.buildFromTemplate(template(actions)))
}
