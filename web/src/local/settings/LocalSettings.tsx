import { Bot, Cpu, Layers, Settings2, Smartphone } from 'lucide-react'

import type { SettingsSection } from '../../features/navigation/routes'
import { SettingsPage } from '../../features/settings/SettingsPage'
import { HarnessesSetting } from '../harnesses/HarnessesSetting'
import { ModelsSetting } from '../models/ModelsSetting'
import { RemoteControlSetting } from '../remoteControl/RemoteControlSetting'
import { TiersSetting } from '../tiers/TiersSetting'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { GeneralSetting } from './GeneralSetting'

export default function LocalSettings({
  section,
  workspace,
}: {
  section: SettingsSection | null
  workspace: LocalWorkspaceState
}) {
  return (
    <SettingsPage
      section={section}
      entries={[
        {
          section: 'general',
          icon: Settings2,
          content: () => <GeneralSetting workspace={workspace} />,
        },
        {
          section: 'harnesses',
          icon: Bot,
          content: () => <HarnessesSetting workspace={workspace} />,
        },
        { section: 'tiers', icon: Layers, content: () => <TiersSetting workspace={workspace} /> },
        { section: 'models', icon: Cpu, content: () => <ModelsSetting workspace={workspace} /> },
        { section: 'remote', icon: Smartphone, content: () => <RemoteControlSetting /> },
      ]}
    />
  )
}
