import { useEffect, useState } from 'react'

import {
  rememberTheme,
  storedTheme,
  type ThemeChoice,
  themeChoice,
} from '../../features/appearance/theme'
import { useFollowedTheme } from '../../features/appearance/useTheme'
import { STRINGS } from '../../strings'
import type { LocalApi, LocalSettings } from '../api'

export function useLocalTheme(
  api: LocalApi | undefined,
  settings: LocalSettings | null,
  setSettings: (settings: LocalSettings) => void,
  report: (message: string) => void,
): [ThemeChoice, (choice: ThemeChoice) => void] {
  const [saving, setSaving] = useState(false)
  const theme = settings === null ? storedTheme() : themeChoice(settings.theme)
  useFollowedTheme(theme)
  const settled = settings !== null
  useEffect(() => {
    if (settled) void api?.showTheme?.(theme)
  }, [api, settled, theme])
  const choose = (choice: ThemeChoice) => {
    rememberTheme(choice)
    if (api === undefined || settings === null || saving) return
    setSettings({ ...settings, theme: choice })
    setSaving(true)
    void api
      .saveSettings({ theme: choice })
      .then(
        (reply) => {
          if (reply.status < 200 || reply.status >= 300)
            report(reply.error ?? STRINGS.errors.local.saveThemePreference)
        },
        () => report(STRINGS.errors.local.saveThemePreference),
      )
      .finally(() => setSaving(false))
  }
  return [theme, choose]
}
