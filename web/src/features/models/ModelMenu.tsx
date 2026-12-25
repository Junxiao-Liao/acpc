import { ChevronDown } from 'lucide-react'
import { lazy, Suspense, useEffect, useState } from 'react'

import { PillButton } from '../../interface/actions/PillButton'
import { classNames } from '../../interface/classNames'
import { Spinner } from '../../interface/feedback/Spinner'
import { SELECT_TRIGGER, SELECT_VARIANTS } from '../../interface/fields/selectStyles'
import { Icon } from '../../interface/Icon'
import { Popover } from '../../interface/overlays/Popover'
import { STRINGS } from '../../strings'
import { usePreload } from '../navigation/usePreload'
import {
  type Agent,
  agentName,
  effortName,
  harnessBeside,
  harnessName,
  isNamed,
} from './agentNames'
import type { EffortControl, ModelChoice, ModelSource } from './modelChoices'

const loadContent = () => import('./ModelMenuContent')

const ModelMenuContent = lazy(loadContent)

const loadSoon = () => void loadContent().catch(() => {})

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

export function ModelMenu({
  label,
  field = false,
  source,
  current,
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
  usePreload(loadContent)
  useEffect(() => {
    if (openSignal > 0) setOpen(true)
  }, [openSignal])
  const effortShown = shownEffort(effort)
  const { agent, program } = shownAgent(current, field)
  const { colon, dot } = STRINGS.common.separators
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
            onPointerEnter={loadSoon}
            onFocus={loadSoon}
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
          <PillButton
            opens
            disabled={disabled}
            onPointerEnter={loadSoon}
            onFocus={loadSoon}
            className="max-w-64 shrink"
          >
            {purpose}
            {agent}
            {effortShown !== undefined && (
              <span className="text-text-tertiary max-sm:sr-only">{` ${effortShown}`}</span>
            )}
            {program !== undefined && <span className="sr-only">{`${dot}${program}`}</span>}
          </PillButton>
        )
      }
    >
      <Suspense
        fallback={
          <div className="flex justify-center p-6">
            <Spinner />
          </div>
        }
      >
        <ModelMenuContent
          source={source}
          current={current}
          effort={effort}
          confirmText={confirmText}
          problem={problem}
          typedHarness={typedHarness}
          onChoose={onChoose}
          onClose={() => setOpen(false)}
        />
      </Suspense>
    </Popover>
  )
}
