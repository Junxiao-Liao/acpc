import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Select } from '../../interface/fields/Select'
import { joinParts, STRINGS } from '../../strings'
import type { TierSetup } from '../api'
import { atOnceOptions } from './atOnceOptions'
import type { ChangeSetup } from './TierGroup'
import { limitOf, limitsOutsideCandidates, withLimit } from './tierSetup'

const TEXT = STRINGS.tiers

export function LimitsGroup({ setup, onChange }: { setup: TierSetup; onChange: ChangeSetup }) {
  const limits = limitsOutsideCandidates(setup)
  if (limits.length === 0) return null
  return (
    <SettingGroup title={TEXT.limits}>
      {limits.map(({ harness_id, model_id }) => {
        const name = joinParts([harness_id, model_id], STRINGS.common.separators.slash)
        const current = limitOf(setup, harness_id, model_id)
        return (
          <SettingRow key={name} title={name}>
            <div className="w-32">
              <Select
                label={TEXT.atOnceOf(name)}
                value={String(current)}
                options={atOnceOptions(current)}
                onChange={(count) =>
                  onChange((next) => withLimit(next, harness_id, model_id, Number(count)))
                }
              />
            </div>
          </SettingRow>
        )
      })}
    </SettingGroup>
  )
}
