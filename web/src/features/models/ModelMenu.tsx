import { lazy, Suspense, useEffect, useState } from 'react'

import { PillButton } from '../../interface/actions/PillButton'
import { Spinner } from '../../interface/feedback/Spinner'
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
  source,
  current,
  effort,
  confirmText,
  problem,
  disabled = false,
  openSignal = 0,
  onOpen,
  onChoose,
}: {
  source: ModelSource
  current: { harness?: string | null; model?: string | null; name?: string }
  effort?: EffortControl
  confirmText?: string
  problem?: string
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
  return (
    <Popover
      label={STRINGS.chat.modelSearch.chooseModelAndEffort}
      side="top"
      align="end"
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (next) onOpen?.()
      }}
      className="flex max-h-[min(28rem,var(--available-height))] w-88 flex-col overflow-hidden"
      trigger={
        <PillButton
          opens
          disabled={disabled}
          aria-label={STRINGS.chat.modelSearch.triggerLabel(shown)}
          className="max-w-64 shrink"
        >
          <ShownTarget harness={current.harness} model={model} effort={effortName} />
        </PillButton>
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
          onChoose={onChoose}
          onClose={() => setOpen(false)}
        />
      </Suspense>
    </Popover>
  )
}
