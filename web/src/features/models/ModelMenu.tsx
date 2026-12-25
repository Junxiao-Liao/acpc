import { ChevronDown } from 'lucide-react'
import { lazy, Suspense, useEffect, useState } from 'react'

import { PillButton } from '../../interface/actions/PillButton'
import { classNames } from '../../interface/classNames'
import { Spinner } from '../../interface/feedback/Spinner'
import { SELECT_TRIGGER, SELECT_VARIANTS } from '../../interface/fields/selectStyles'
import { Icon } from '../../interface/Icon'
import { Popover } from '../../interface/overlays/Popover'
import { joinParts, STRINGS } from '../../strings'
import type { EffortControl, ModelChoice, ModelSource } from './modelChoices'

const ModelMenuContent = lazy(() => import('./ModelMenuContent'))

const SEPARATORS = STRINGS.common.separators

function ShownTarget({
  harness,
  model,
  effort,
}: {
  harness?: string | null
  model?: string | null
  effort?: string
}) {
  const named = typeof model === 'string' && model !== ''
  return (
    <>
      {named && typeof harness === 'string' && (
        <span className="max-md:hidden">{`${harness}${SEPARATORS.slash}`}</span>
      )}
      {named ? model : (harness ?? STRINGS.home.defaultModel)}
      {effort !== undefined && (
        <span className="max-md:hidden">{`${SEPARATORS.dot}${effort}`}</span>
      )}
    </>
  )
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
  current: { harness?: string | null; model?: string | null; name?: string }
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
  const effortName = effort?.options.find(({ value }) => value === effort.current)?.name
  const model = current.name ?? current.model
  const target = joinParts([current.harness, model], SEPARATORS.slash)
  const shown = joinParts([target === '' ? STRINGS.home.defaultModel : target, effortName])
  const name = STRINGS.chat.modelSearch.triggerLabel(shown)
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
      className="flex max-h-[min(28rem,var(--available-height))] w-88 flex-col overflow-hidden"
      trigger={
        field ? (
          <button
            type="button"
            disabled={disabled}
            aria-label={label === undefined ? name : `${label}${SEPARATORS.colon}${shown}`}
            className={classNames(SELECT_TRIGGER, SELECT_VARIANTS.field)}
          >
            <span className="min-w-0 flex-1 truncate">{target}</span>
            <Icon icon={ChevronDown} className="text-text-tertiary" />
          </button>
        ) : (
          <PillButton opens disabled={disabled} aria-label={name} className="max-w-64 shrink">
            <ShownTarget harness={current.harness} model={model} effort={effortName} />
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
