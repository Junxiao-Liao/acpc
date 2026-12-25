import type { BrowserWindow, BrowserWindowConstructorOptions } from 'electron'
import { nativeTheme } from 'electron'

import { remember, remembered, type ThemeChoice } from '../remembered'

const BAR_HEIGHT = 51
const LIGHT = { color: '#fdfdfc', symbolColor: '#55544e' }
const DARK = { color: '#1f1f1d', symbolColor: '#c0beb5' }
const IS_MAC = process.platform === 'darwin'

const shades = () => (nativeTheme.shouldUseDarkColors ? DARK : LIGHT)

export function applyTheme(choice: ThemeChoice): void {
  nativeTheme.themeSource = choice === 'auto' ? 'system' : choice
}

export function changeTheme(choice: ThemeChoice): void {
  if (remembered().theme !== choice) remember({ theme: choice })
  applyTheme(choice)
}

export const pageAsFrame = (): BrowserWindowConstructorOptions => ({
  titleBarStyle: 'hidden',
  titleBarOverlay: IS_MAC ? true : { ...shades(), height: BAR_HEIGHT },
  trafficLightPosition: { x: 18, y: 19 },
  backgroundColor: shades().color,
})

export function followTheme(window: BrowserWindow): void {
  const update = () => {
    if (window.isDestroyed()) return
    window.setBackgroundColor(shades().color)
    if (!IS_MAC) window.setTitleBarOverlay({ ...shades(), height: BAR_HEIGHT })
  }
  nativeTheme.on('updated', update)
  window.once('closed', () => nativeTheme.off('updated', update))
}
