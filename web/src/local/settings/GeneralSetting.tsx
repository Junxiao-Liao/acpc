import { APPROVAL_MODES } from '../../features/models/approvalModes'
import { AppearanceRow } from '../../features/settings/AppearanceRow'
import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Select } from '../../interface/fields/Select'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import { errorMessage, requireSuccess } from '../api'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'

const MODES = APPROVAL_MODES.map(({ value, name, description }) => ({
  value,
  label: name,
  description,
}))

export function GeneralSetting({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, settings, refresh, report } = workspace
  const tell = useProblem(report)
  const changeApprovals = async (approval_mode: string) => {
    if (api === undefined) return
    tell(null)
    try {
      requireSuccess(await api.saveSettings({ approval_mode }))
      await refresh()
    } catch (error) {
      tell(errorMessage(error, STRINGS.errors.local.saveApprovals))
    }
  }
  return (
    <SettingGroup>
      <AppearanceRow theme={workspace.theme} onTheme={workspace.setTheme} />
      <SettingRow title={STRINGS.settings.approvals}>
        <div className="w-40">
          <Select
            label={STRINGS.settings.approvals}
            value={settings?.approval_mode ?? MODES[0].value}
            options={MODES}
            disabled={settings === null}
            onChange={(mode) => void changeApprovals(mode)}
          />
        </div>
      </SettingRow>
    </SettingGroup>
  )
}
