import { useState } from 'react'
import { STRINGS } from '../../strings'
import type { DelegationPolicy, Harness, TierSetup } from '../api'
import { withMode } from './tierSetup'

type TopologySelectorProps = {
  harnesses: Harness[]
  setup: TierSetup
  change: (update: (current: TierSetup) => TierSetup) => void
}

const MODES = [
  ['solo', STRINGS.common.tiers.solo],
  ['two_tier', STRINGS.common.tiers.two],
  ['three_tier', STRINGS.common.tiers.three],
] as const

const POLICIES: ReadonlyArray<[DelegationPolicy, string]> = [
  ['flexible', STRINGS.settings.tiers.delegationOptional],
  ['coordinator', STRINGS.settings.tiers.delegationRequired],
]

function TaskTimeoutField({
  seconds,
  onChange,
}: {
  seconds: number
  onChange: (seconds: number) => void
}) {
  const [text, setText] = useState(String(seconds))
  return (
    <label>
      <span>{STRINGS.settings.tiers.taskTimeout}</span>
      <input
        type="number"
        min="1"
        max="86400"
        required
        value={text}
        onChange={(event) => {
          setText(event.currentTarget.value)
          if (event.currentTarget.validity.valid) onChange(event.currentTarget.valueAsNumber)
        }}
      />
    </label>
  )
}

export function TopologySelector({ harnesses, setup, change }: TopologySelectorProps) {
  return (
    <>
      <fieldset className="secret-tools" aria-label={STRINGS.settings.tiers.mode}>
        {MODES.map(([mode, label]) => (
          <button
            key={mode}
            type="button"
            aria-pressed={setup.tier_mode === mode}
            className={setup.tier_mode === mode ? undefined : 'quiet-button'}
            onClick={() => change((current) => withMode(current, mode, harnesses))}
          >
            {label}
          </button>
        ))}
      </fieldset>
      {setup.tier_mode !== 'solo' && (
        <div className="tier-options">
          <label>
            <span>{STRINGS.settings.tiers.delegation}</span>
            <select
              value={setup.delegation_policy}
              onChange={(event) => {
                const policy = POLICIES.find(([value]) => value === event.currentTarget.value)?.[0]
                if (policy !== undefined)
                  change((current) => ({ ...current, delegation_policy: policy }))
              }}
            >
              {POLICIES.map(([policy, label]) => (
                <option key={policy} value={policy}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <TaskTimeoutField
            seconds={setup.delegation_timeout_secs}
            onChange={(seconds) =>
              change((current) => ({ ...current, delegation_timeout_secs: seconds }))
            }
          />
          <label className="inline-control">
            <input
              type="checkbox"
              checked={setup.delegation_include_session_brief}
              onChange={(event) => {
                const include = event.currentTarget.checked
                change((current) => ({ ...current, delegation_include_session_brief: include }))
              }}
            />
            {STRINGS.settings.tiers.shareProgress}
          </label>
        </div>
      )}
    </>
  )
}
