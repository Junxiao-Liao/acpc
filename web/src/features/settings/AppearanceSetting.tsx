import { Monitor, Moon, Sun } from 'lucide-react'

import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { STRINGS } from '../../strings'
import type { ThemeChoice } from '../appearance/theme'

const CHOICES = [
  { value: 'auto', label: STRINGS.settings.theme.auto, icon: Monitor },
  { value: 'light', label: STRINGS.settings.theme.light, icon: Sun },
  { value: 'dark', label: STRINGS.settings.theme.dark, icon: Moon },
] as const

export function AppearanceSetting({
  theme,
  onTheme,
}: {
  theme: ThemeChoice
  onTheme: (choice: ThemeChoice) => void
}) {
  return (
    <div className="max-w-sm">
      <SegmentedControl
        label={STRINGS.settings.theme.theme}
        value={theme}
        options={CHOICES}
        onChange={onTheme}
      />
    </div>
  )
}
