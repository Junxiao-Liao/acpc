import { useEffect, useState } from 'react'

import { applyTheme, rememberTheme, storedTheme, type ThemeChoice } from './theme'

export function useFollowedTheme(theme: ThemeChoice): void {
  useEffect(() => {
    applyTheme(theme)
    if (theme !== 'auto') return
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    const update = () => applyTheme('auto')
    media.addEventListener('change', update)
    return () => media.removeEventListener('change', update)
  }, [theme])
}

export function useStoredTheme(): [ThemeChoice, (choice: ThemeChoice) => void] {
  const [theme, setTheme] = useState<ThemeChoice>(storedTheme)
  useFollowedTheme(theme)
  return [
    theme,
    (choice) => {
      setTheme(choice)
      rememberTheme(choice)
    },
  ]
}
