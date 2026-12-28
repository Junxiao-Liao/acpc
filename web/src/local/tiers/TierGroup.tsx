import { Plus } from 'lucide-react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import type { Harness, TierSetup } from '../api'
import { CandidateRow, ROW_COLUMNS } from './CandidateRow'
import {
  addCandidate,
  candidatesOf,
  changeCandidate,
  type DownstreamTier,
  limitOf,
  removeCandidate,
  repeatsEarlierCandidate,
  withLimit,
} from './tierSetup'

const TEXT = STRINGS.tiers

export type ChangeSetup = (update: (setup: TierSetup) => TierSetup) => void

function ColumnTitles() {
  return (
    <div aria-hidden="true" className="hidden px-4 py-2 @2xl:block">
      <div className={`${ROW_COLUMNS} text-note text-text-tertiary`}>
        <span className="col-start-2 pl-1">{TEXT.columns.effort}</span>
        <span className="pl-1">{TEXT.columns.intelligence}</span>
        <span className="pl-1">{TEXT.columns.atOnce}</span>
      </div>
    </div>
  )
}

export function LeadGroup({
  setup,
  harnesses,
  onChange,
}: {
  setup: TierSetup
  harnesses: Harness[]
  onChange: ChangeSetup
}) {
  return (
    <SettingGroup title={TEXT.roles.lead}>
      <CandidateRow
        name={TEXT.lead}
        value={{
          harness_id: setup.lead_harness ?? '',
          model_id: setup.lead_model,
          effort: setup.lead_effort,
        }}
        harnesses={harnesses}
        onChange={({ harness_id, model_id, effort }) =>
          onChange((current) => ({
            ...current,
            lead_harness: harness_id,
            lead_model: model_id,
            lead_effort: effort,
          }))
        }
      />
    </SettingGroup>
  )
}

type TierRow = { tier: DownstreamTier; index: number }

function warningOf(setup: TierSetup, row: TierRow, unlimited: TierRow | undefined) {
  if (repeatsEarlierCandidate(setup, row.tier, row.index)) return TEXT.repeated
  return unlimited?.tier === row.tier && unlimited.index === row.index
    ? TEXT.subscription
    : undefined
}

export function TierGroup({
  tier,
  setup,
  harnesses,
  unlimited,
  onChange,
}: {
  tier: DownstreamTier
  unlimited: TierRow | undefined
  setup: TierSetup
  harnesses: Harness[]
  onChange: ChangeSetup
}) {
  const candidates = candidatesOf(setup, tier)
  const rows = candidates.map((candidate, index) => ({
    candidate,
    index,
    name: `${TEXT[tier]} ${index + 1}`,
  }))
  return (
    <SettingGroup title={TEXT.roles[tier]}>
      <ColumnTitles />
      {rows.map(({ candidate, index, name }) => (
        <CandidateRow
          key={name}
          name={name}
          value={candidate}
          harnesses={harnesses}
          warning={warningOf(setup, { tier, index }, unlimited)}
          standing={{
            intelligence: candidate.intelligence,
            atOnce: limitOf(setup, candidate.harness_id, candidate.model_id),
            onIntelligence: (intelligence) =>
              onChange((current) => changeCandidate(current, tier, index, { intelligence })),
            note: candidate.note,
            onNote: (note) =>
              onChange((current) => changeCandidate(current, tier, index, { note })),
            onAtOnce: (count) =>
              onChange((current) =>
                withLimit(current, candidate.harness_id, candidate.model_id, count),
              ),
            onRemove:
              candidates.length > 1
                ? () => onChange((current) => removeCandidate(current, tier, index))
                : undefined,
          }}
          onChange={(change) =>
            onChange((current) => changeCandidate(current, tier, index, change))
          }
        />
      ))}
      <div className="p-1.5">
        <Button
          variant="ghost"
          icon={Plus}
          aria-label={TEXT.addTo(TEXT.roles[tier])}
          className="w-full justify-start"
          onClick={() => onChange((current) => addCandidate(current, tier, harnesses))}
        >
          {TEXT.add}
        </Button>
      </div>
    </SettingGroup>
  )
}
