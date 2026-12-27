import path from 'node:path'

import type { BrowserWindow, BrowserWindowConstructorOptions, Rectangle } from 'electron'
import { app, screen } from 'electron'

import { remember, remembered, type WindowName } from '../remembered'

type Size = { width: number; height: number }

const USUAL: Record<WindowName, Size> = {
  launcher: { width: 720, height: 600 },
  local: { width: 1200, height: 820 },
  server: { width: 1200, height: 820 },
}

const SMALLEST: Size = { width: 640, height: 480 }

const STEP_BESIDE = 24

const overlaps = (place: Rectangle, area: Rectangle): boolean =>
  place.x < area.x + area.width &&
  place.x + place.width > area.x &&
  place.y < area.y + area.height &&
  place.y + place.height > area.y

function placeBeside(window: BrowserWindow): Rectangle {
  const { x, y, width, height } = window.getNormalBounds()
  return { x: x + STEP_BESIDE, y: y + STEP_BESIDE, width, height }
}

export function windowPlace(
  name: WindowName,
  beside?: BrowserWindow,
): BrowserWindowConstructorOptions {
  const place = beside === undefined ? remembered().windows[name] : placeBeside(beside)
  const visible =
    place !== undefined && screen.getAllDisplays().some(({ workArea }) => overlaps(place, workArea))
  return {
    icon: path.join(app.getAppPath(), 'assets', 'icon.png'),
    ...(visible ? place : USUAL[name]),
    minWidth: SMALLEST.width,
    minHeight: SMALLEST.height,
  }
}

export function rememberPlace(window: BrowserWindow, name: WindowName): void {
  const save = () => {
    if (window.isDestroyed()) return
    remember({ windows: { ...remembered().windows, [name]: window.getNormalBounds() } })
  }
  window.on('close', save)
  app.prependListener('before-quit', save)
  window.once('closed', () => app.off('before-quit', save))
}
