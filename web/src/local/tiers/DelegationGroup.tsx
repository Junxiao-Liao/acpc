import { useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { Switch } from '../../interface/fields/Switch'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import type { DelegationPolicy, TierSetup } from '../api'
import type { ChangeSetup } from './TierGroup'

const TEXT = STRINGS.tiers

const POLICIES: ReadonlyArray<{ value: DelegationPolicy; label: string }> = [
  { value: 'flexible', label: TEXT.handChoices.flexible },
  { value: 'coordinator', label: TEXT.handChoices.coordinator },
]

const wholeSeconds = (text: string): number | null =>
  /^[1-9]\d*$/.test(text.trim()) ? Number(text) : null

function SecondsField({
  seconds,
  onChange,
}: {
  seconds: number
  onChange: (seconds: number) => void
}) {
  const [typed, setTyped] = useState<string | null>(null)
  const text = typed ?? String(seconds)
  const finish = () => {
    const next = wholeSeconds(text)
    if (next !== null && next !== seconds) onChange(next)
    setTyped(null)
  }
  return (
    <div className="flex w-28 items-center gap-2">
      <TextField
        hideLabel
        label={TEXT.timePerTask}
        inputMode="numeric"
        value={text}
        className="text-right tabular-nums"
        onChange={(event) => setTyped(event.currentTarget.value.replace(/\D/g, ''))}
        onBlur={finish}
        onKeyDown={(event) => {
          if (event.key === 'Enter') finish()
        }}
      />
      <span className="text-text-secondary">{TEXT.seconds}</span>
    </div>
  )
}

export function DelegationGroup({ setup, onChange }: { setup: TierSetup; onChange: ChangeSetup }) {
  return (
    <SettingGroup title={TEXT.delegation}>
      <SettingRow title={TEXT.hand}>
        <div className="w-56 max-w-full">
          <SegmentedControl
            label={TEXT.hand}
            value={setup.delegation_policy}
            options={POLICIES}
            onChange={(delegation_policy) =>
              onChange((current) => ({ ...current, delegation_policy }))
            }
          />
        </div>
      </SettingRow>
      <SettingRow title={TEXT.timePerTask}>
        <SecondsField
          seconds={setup.delegation_timeout_secs}
          onChange={(delegation_timeout_secs) =>
            onChange((current) => ({ ...current, delegation_timeout_secs }))
          }
        />
      </SettingRow>
      <div className="px-4 py-2">
        <Switch
          label={TEXT.shareGoal}
          checked={setup.delegation_include_session_brief}
          onChange={(delegation_include_session_brief) =>
            onChange((current) => ({ ...current, delegation_include_session_brief }))
          }
        />
      </div>
    </SettingGroup>
  )
}
