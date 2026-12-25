import { Bot, Cpu, Layers, SunMoon } from 'lucide-react'

import type { SettingsSection } from '../../features/navigation/routes'
import { AppearanceSetting } from '../../features/settings/AppearanceSetting'
import { SettingsPage } from '../../features/settings/SettingsPage'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { HarnessesPanel } from './HarnessesPanel'
import { TiersPanel } from './TiersPanel'

export default function LocalSettings({
  section,
  workspace,
}: {
  section: SettingsSection | null
  workspace: LocalWorkspaceState
}) {
  const { api, refresh, report } = workspace
  const harnesses = workspace.harnesses ?? []
  return (
    <SettingsPage
      section={section}
      entries={[
        {
          section: 'appearance',
          icon: SunMoon,
          content: () => <AppearanceSetting theme={workspace.theme} onTheme={workspace.setTheme} />,
        },
        {
          section: 'harnesses',
          icon: Bot,
          content: () => (
            <HarnessesPanel api={api} harnesses={harnesses} onChanged={refresh} report={report} />
          ),
        },
        {
          section: 'tiers',
          icon: Layers,
          content: () => <TiersPanel harnesses={harnesses} view="tiers" onSaved={refresh} />,
        },
        {
          section: 'models',
          icon: Cpu,
          content: () => <TiersPanel harnesses={harnesses} view="models" onSaved={refresh} />,
        },
      ]}
    />
  )
}
