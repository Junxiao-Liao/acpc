import { ChevronDown } from 'lucide-react'
import { useEffect, useState } from 'react'

import type { NextTurnAgent } from '../../hosted/controls/nextTurn'
import { PillButton } from '../../interface/actions/PillButton'
import { classNames } from '../../interface/classNames'
import { SELECT_TRIGGER, SELECT_VARIANTS } from '../../interface/fields/selectStyles'
import { Icon } from '../../interface/Icon'
import { Popover } from '../../interface/overlays/Popover'
import { joinParts, STRINGS } from '../../strings'
import {
  type Agent,
  agentInHarness,
  agentName,
  effortName,
  harnessBeside,
  harnessName,
  isNamed,
} from './agentNames'
import { ModelMenuContent } from './ModelMenuContent'
import type { EffortControl, ModelChoice, ModelSource } from './modelChoices'

function shownEffort({ current, options = [] }: Partial<EffortControl> = {}): string | undefined {
  const chosen = options.find(({ value }) => value === current)
  return chosen === undefined ? undefined : effortName(chosen.value, chosen.name)
}

function shownAgent(current: Agent, field: boolean): { agent: string; program?: string } {
  const fallback = current.givenName ?? STRINGS.home.defaultModel
  if (!field || isNamed(current.model) || !isNamed(current.harness))
    return { agent: agentName(current) ?? fallback, program: harnessBeside(current) }
  return { agent: fallback, program: harnessName(current.harness) }
}

function shownNext(current: Agent, next: NextTurnAgent, effort?: EffortControl): string {
  const { harness, model } = next
  const agent =
    harness !== current.harness
      ? agentInHarness(next)
      : model !== current.model
        ? agentName(next)
        : undefined
  const chosen = shownEffort({ ...effort, current: next.effort }) ?? next.effort
  return joinParts([agent, chosen], ' ')
}

export function ModelMenu({
  label,
  field = false,
  source,
  current,
  next,
  effort,
  confirmText,
  problem,
  typedHarness,
  disabled = false,
  openSignal = 0,
  onOpen,
  onChoose,
}: {
  label?: string
  field?: boolean
  source: ModelSource
  current: Agent
  next?: NextTurnAgent
  effort?: EffortControl
  confirmText?: string
  problem?: string
  typedHarness?: string
  disabled?: boolean
  openSignal?: number
  onOpen?: () => void
  onChoose: (choice: ModelChoice) => Promise<boolean>
}) {
  const [open, setOpen] = useState(false)
  useEffect(() => {
    if (openSignal > 0) setOpen(true)
  }, [openSignal])
  const effortShown = shownEffort(effort)
  const { agent, program } = shownAgent(current, field)
  const { colon, dot, change } = STRINGS.common.separators
  const purpose = (
    <span className="sr-only">{`${label ?? STRINGS.chat.modelSearch.model}${colon}`}</span>
  )
  return (
    <Popover
      label={STRINGS.chat.modelSearch.chooseModelAndEffort}
      side={field ? 'bottom' : 'top'}
      align={field ? 'start' : 'end'}
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (next) onOpen?.()
      }}
      className="flex max-h-[min(28rem,var(--available-height))] w-96 flex-col overflow-hidden"
      trigger={
        field ? (
          <button
            type="button"
            disabled={disabled}
            className={classNames(SELECT_TRIGGER, SELECT_VARIANTS.field)}
          >
            <span className="flex min-w-0 flex-1 items-baseline gap-2">
              {purpose}
              <span className="truncate">{agent}</span>
              {program !== undefined && (
                <>
                  <span className="sr-only">{dot}</span>
                  <span className="shrink-0 text-meta text-text-tertiary">{program}</span>
                </>
              )}
            </span>
            <Icon icon={ChevronDown} className="text-text-tertiary" />
          </button>
        ) : (
          <PillButton opens disabled={disabled} className="max-w-64 shrink">
            {purpose}
            {agent}
            {effortShown !== undefined && (
              <span className="text-text-tertiary max-sm:sr-only">{` ${effortShown}`}</span>
            )}
            {program !== undefined && <span className="sr-only">{`${dot}${program}`}</span>}
            {next !== undefined && `${change}${shownNext(current, next, effort)}`}
          </PillButton>
        )
      }
    >
      <ModelMenuContent
        source={source}
        current={next ?? current}
        effort={effort && { ...effort, current: next?.effort ?? effort.current }}
        confirmText={confirmText}
        problem={problem}
        typedHarness={typedHarness}
        onChoose={onChoose}
        onClose={() => setOpen(false)}
      />
    </Popover>
  )
}
