import type { DelegationPolicy, TierMode } from '../api'
import { STRINGS } from '../../strings'

type TopologySelectorProps = {
  tierMode: TierMode
  setTierMode: (mode: TierMode) => void
  delegationPolicy: DelegationPolicy
  setDelegationPolicy: (policy: DelegationPolicy) => void
  delegationTimeoutSecs: string
  setDelegationTimeoutSecs: (value: string) => void
  includeSessionBrief: boolean
  setIncludeSessionBrief: (value: boolean) => void
}

export function TopologySelector({
  tierMode,
  setTierMode,
  delegationPolicy,
  setDelegationPolicy,
  delegationTimeoutSecs,
  setDelegationTimeoutSecs,
  includeSessionBrief,
  setIncludeSessionBrief,
}: TopologySelectorProps) {
  return (
    <>
      <div className="secret-tools" role="group" aria-label={STRINGS.settings.fusion.tierMode}>
        {(['solo', 'two_tier', 'three_tier'] as const).map((mode) => (
          <button
            key={mode}
            type="button"
            className={tierMode === mode ? undefined : 'quiet-button'}
            onClick={() => setTierMode(mode)}
          >
            {mode === 'solo'
              ? STRINGS.common.tiers.solo
              : mode === 'two_tier'
                ? STRINGS.common.tiers.two
                : STRINGS.common.tiers.three}
          </button>
        ))}
      </div>

      <div className="delegation-policy-field" role="group" aria-label={STRINGS.settings.fusion.delegationPolicy}>
        <span className="effort-label">{STRINGS.settings.fusion.delegationPolicy}</span>
        <button
          type="button"
          className={delegationPolicy === 'flexible' ? undefined : 'quiet-button'}
          aria-pressed={delegationPolicy === 'flexible'}
          onClick={() => setDelegationPolicy('flexible')}
        >
          {STRINGS.settings.fusion.flexible}
        </button>
        <button
          type="button"
          className={delegationPolicy === 'coordinator' ? undefined : 'quiet-button'}
          aria-pressed={delegationPolicy === 'coordinator'}
          onClick={() => setDelegationPolicy('coordinator')}
        >
          {STRINGS.settings.fusion.coordinator}
        </button>
      </div>
      <p className="muted-block">{STRINGS.settings.fusion.delegationDescription}</p>

      <label htmlFor="fusion-delegation-timeout">{STRINGS.settings.fusion.delegationTimeout}</label>
      <input
        id="fusion-delegation-timeout"
        type="number"
        min="1"
        max="86400"
        value={delegationTimeoutSecs}
        onChange={(event) => setDelegationTimeoutSecs(event.currentTarget.value)}
      />
      <p className="muted-block">{STRINGS.settings.fusion.delegationTimeoutDescription}</p>

      <label>
        <input
          type="checkbox"
          checked={includeSessionBrief}
          onChange={(event) => setIncludeSessionBrief(event.currentTarget.checked)}
        />{' '}
        {STRINGS.settings.fusion.sessionBrief}
      </label>
      <p className="muted-block">{STRINGS.settings.fusion.sessionBriefDescription}</p>
    </>
  )
}
