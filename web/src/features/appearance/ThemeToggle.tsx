import { useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import type { ThemeChoice } from './theme'
import { applyTheme, rememberTheme, storedTheme } from './theme'

export function ThemeToggle({
  controlledChoice,
  onControlledChoice,
  disabled = false,
}: {
  controlledChoice?: ThemeChoice
  onControlledChoice?: (choice: ThemeChoice) => void
  disabled?: boolean
} = {}) {
  const [localChoice, setLocalChoice] = useState<ThemeChoice>(() => storedTheme())
  const controlled = controlledChoice !== undefined && onControlledChoice !== undefined
  const choice = controlled ? controlledChoice : localChoice
  useEffect(() => {
    applyTheme(choice)
    if (choice !== 'auto') return
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    const update = () => applyTheme('auto')
    media.addEventListener('change', update)
    return () => media.removeEventListener('change', update)
  }, [choice])
  return (
    <label className="theme-toggle">
      <span>{STRINGS.settings.theme.theme}</span>
      <select
        aria-label={STRINGS.settings.theme.theme}
        value={choice}
        disabled={disabled}
        onChange={(event) => {
          const next =
            event.currentTarget.value === 'light' || event.currentTarget.value === 'dark'
              ? event.currentTarget.value
              : 'auto'
          if (controlled) onControlledChoice(next)
          else {
            setLocalChoice(next)
            rememberTheme(next)
          }
        }}
      >
        <option value="auto">{STRINGS.settings.theme.auto}</option>
        <option value="light">{STRINGS.settings.theme.light}</option>
        <option value="dark">{STRINGS.settings.theme.dark}</option>
      </select>
    </label>
  )
}
