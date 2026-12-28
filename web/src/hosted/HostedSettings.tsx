import {
  CircleUser,
  KeyRound,
  ScrollText,
  Server,
  Settings2,
  Sparkles,
  UsersRound,
} from 'lucide-react'

import type { ThemeChoice } from '../features/appearance/theme'
import type { SettingsSection } from '../features/navigation/routes'
import { AppearanceRow } from '../features/settings/AppearanceRow'
import { SettingGroup } from '../features/settings/SettingGroup'
import { SettingRow } from '../features/settings/SettingRow'
import { SettingsPage } from '../features/settings/SettingsPage'
import { Button } from '../interface/actions/Button'
import { Switch } from '../interface/fields/Switch'
import { STRINGS } from '../strings'
import { LogSettings } from './administration/LogSettings'
import { PeopleSettings } from './administration/PeopleSettings'
import { ServerSettings } from './administration/ServerSettings'
import { PasswordRow } from './auth/PasswordRow'
import { ModelsSettings } from './models/ModelsSettings'
import type { Identity } from './types'

const TEXT = STRINGS.settings

const adminEntries = (you: string) => [
  {
    section: 'shared-models' as const,
    icon: KeyRound,
    content: () => <ModelsSettings key="everybody" scope="everybody" />,
  },
  {
    section: 'people' as const,
    icon: UsersRound,
    content: () => <PeopleSettings you={you} />,
  },
  {
    section: 'server' as const,
    icon: Server,
    content: () => <ServerSettings />,
  },
  {
    section: 'log' as const,
    icon: ScrollText,
    content: () => <LogSettings />,
  },
]

export default function HostedSettings({
  section,
  identity,
  theme,
  onTheme,
  notifications,
  onSignOut,
}: {
  section: SettingsSection | null
  identity: Identity | null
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
              <SettingRow title={identity?.name ?? ''} detail={TEXT.signedIn}>
                <Button onClick={onSignOut}>{STRINGS.works.sidebar.signOut}</Button>
              </SettingRow>
              <PasswordRow />
            </SettingGroup>
          ),
        },
        {
          section: 'my-models',
          icon: Sparkles,
          content: () => <ModelsSettings key="mine" scope="mine" />,
        },
        ...(identity?.admin === true ? adminEntries(identity.name) : []),
      ]}
    />
  )
}
