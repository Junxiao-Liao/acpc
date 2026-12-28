import { X } from 'lucide-react'
import type { ReactNode } from 'react'

import { effortName } from '../../features/models/agentNames'
import { ModelMenu } from '../../features/models/ModelMenu'
import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { Select } from '../../interface/fields/Select'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import { modelChoiceOf, modelGroups } from '../models/harnessModels'
import { atOnceOptions } from './atOnceOptions'
import { NoteField } from './NoteField'
import { type Composition, effortOptions, INTELLIGENCE_LEVELS } from './tierSetup'

const TEXT = STRINGS.tiers

export const ROW_COLUMNS =
  'grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2 @2xl:grid-cols-[minmax(0,1fr)_7.5rem_5.5rem_6.5rem_2.25rem]'

const FIELDS = 'col-span-2 grid grid-cols-[1.15fr_0.95fr_1.1fr] gap-2 @2xl:contents'

const INTELLIGENCE = INTELLIGENCE_LEVELS.map((level) => ({
  value: String(level),
  label: TEXT.intelligence(level),
}))

function Column({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <span aria-hidden="true" className="block pb-1 text-note text-text-tertiary @2xl:hidden">
        {title}
      </span>
      {children}
    </div>
  )
}

type Standing = {
  intelligence: number
  atOnce: number
  note: string | null
  onIntelligence: (level: number) => void
  onAtOnce: (count: number) => void
  onNote: (note: string | null) => void
  onRemove?: () => void
}

export function CandidateRow({
  name,
  value,
  harnesses,
  standing,
  warning,
  onChange,
}: {
  name: string
  value: Composition
  harnesses: Harness[]
  standing?: Standing
  warning?: string
  onChange: (change: Composition) => void
}) {
  const harness = harnesses.find(({ id }) => id === value.harness_id)
  const efforts = effortOptions(harness, value.model_id)
  const model = modelChoiceOf(harnesses, value.harness_id, value.model_id)
  const effort = value.effort ?? ''
  const known = efforts.some((option) => option.value === effort)
  const effortChoices = [
    { value: '', label: TEXT.usualEffort },
    ...efforts.map((option) => ({
      value: option.value,
      label: effortName(option.value, option.name),
    })),
    ...(effort !== '' && !known ? [{ value: effort, label: effortName(effort) }] : []),
  ]
  return (
    <div className="px-4 py-3">
      <div className={ROW_COLUMNS}>
        <div
          className={classNames(
            'col-start-1 row-start-1',
            standing?.onRemove === undefined && '@max-2xl:col-span-2',
          )}
        >
          <ModelMenu
            field
            label={TEXT.modelOf(name)}
            source={{ kind: 'known', groups: modelGroups(harnesses) }}
            current={{ harness: value.harness_id, model: model.id, givenName: model.name }}
            typedHarness={value.harness_id}
            onChoose={async (choice) => {
              const next = choice.id === '' ? null : choice.id
              const offered = effortOptions(
                harnesses.find(({ id }) => id === choice.harness),
                next,
              ).some((option) => option.value === value.effort)
              onChange({
                harness_id: choice.harness,
                model_id: next,
                effort: offered ? value.effort : null,
              })
              return true
            }}
          />
        </div>
        <div className={FIELDS}>
          <Column title={TEXT.columns.effort}>
            <Select
              label={TEXT.effortOf(name)}
              value={effort}
              options={effortChoices}
              onChange={(next) => onChange({ ...value, effort: next === '' ? null : next })}
            />
          </Column>
          {standing !== undefined && (
            <>
              <Column title={TEXT.columns.intelligence}>
                <Select
                  label={TEXT.intelligenceOf(name)}
                  value={String(standing.intelligence)}
                  options={INTELLIGENCE}
                  onChange={(level) => standing.onIntelligence(Number(level))}
                />
              </Column>
              <Column title={TEXT.columns.atOnce}>
                <Select
                  label={TEXT.atOnceOf(name)}
                  value={String(standing.atOnce)}
                  options={atOnceOptions(standing.atOnce)}
                  onChange={(count) => standing.onAtOnce(Number(count))}
                />
              </Column>
            </>
          )}
        </div>
        {standing?.onRemove !== undefined && (
          <div className="col-start-2 row-start-1 @2xl:col-start-5">
            <IconButton icon={X} label={TEXT.remove(name)} onClick={standing.onRemove} />
          </div>
        )}
      </div>
      {standing !== undefined && (
        <div className="mt-2">
          <NoteField name={name} note={standing.note} onChange={standing.onNote} />
        </div>
      )}
      {warning !== undefined && <p className="mt-2 text-meta text-warning">{warning}</p>}
    </div>
  )
}
