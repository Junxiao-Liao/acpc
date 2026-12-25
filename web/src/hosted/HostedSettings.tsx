import { CircleUser, Settings2 } from 'lucide-react'

import type { ThemeChoice } from '../features/appearance/theme'
import type { SettingsSection } from '../features/navigation/routes'
import { AppearanceRow } from '../features/settings/AppearanceRow'
import { SettingGroup } from '../features/settings/SettingGroup'
import { SettingRow } from '../features/settings/SettingRow'
import { SettingsPage } from '../features/settings/SettingsPage'
import { Button } from '../interface/actions/Button'
import { Switch } from '../interface/fields/Switch'
import { STRINGS } from '../strings'

const TEXT = STRINGS.settings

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
          section: 'general',
          icon: Settings2,
          content: () => (
            <SettingGroup>
              <AppearanceRow theme={theme} onTheme={onTheme} />
              <div className="px-4 py-3">
                <Switch
                  label={TEXT.notifications.title}
                  detail={
                    notifications.available
                      ? TEXT.notifications.detail
                      : TEXT.notifications.unavailable
                  }
                  checked={notifications.on}
                  disabled={!notifications.available || notifications.working}
                  onChange={notifications.toggle}
                />
              </div>
            </SettingGroup>
          ),
        },
        {
          section: 'account',
          icon: CircleUser,
          content: () => (
            <SettingGroup>
              <SettingRow title={email} detail={TEXT.signedIn}>
                <Button onClick={onSignOut}>{STRINGS.works.sidebar.signOut}</Button>
              </SettingRow>
            </SettingGroup>
          ),
        },
      ]}
    />
  )
}
