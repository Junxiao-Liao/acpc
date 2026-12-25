import { Bell, CircleUser, SunMoon } from 'lucide-react'

import type { ThemeChoice } from '../features/appearance/theme'
import type { SettingsSection } from '../features/navigation/routes'
import { AppearanceSetting } from '../features/settings/AppearanceSetting'
import { SettingRow } from '../features/settings/SettingRow'
import { SettingsPage } from '../features/settings/SettingsPage'
import { Button } from '../interface/actions/Button'
import { Switch } from '../interface/fields/Switch'
import { STRINGS } from '../strings'

export default function HostedSettings({
  section,
  email,
  theme,
  onTheme,
  notifications,
  onSignOut,
}: {
  section: SettingsSection | null
  email: string
  theme: ThemeChoice
  onTheme: (choice: ThemeChoice) => void
  notifications: { available: boolean; on: boolean; working: boolean; toggle: () => void }
  onSignOut: () => void
}) {
  return (
    <SettingsPage
      section={section}
      entries={[
        {
          section: 'appearance',
          icon: SunMoon,
          content: () => <AppearanceSetting theme={theme} onTheme={onTheme} />,
        },
        {
          section: 'notifications',
          icon: Bell,
          content: () =>
            notifications.available ? (
              <Switch
                label={STRINGS.settings.notifications.detail}
                checked={notifications.on}
                disabled={notifications.working}
                onChange={notifications.toggle}
              />
            ) : (
              <p className="text-text-secondary">{STRINGS.settings.notifications.unavailable}</p>
            ),
        },
        {
          section: 'account',
          icon: CircleUser,
          content: () => (
            <SettingRow title={email}>
              <Button onClick={onSignOut}>{STRINGS.works.sidebar.signOut}</Button>
            </SettingRow>
          ),
        },
      ]}
    />
  )
}
