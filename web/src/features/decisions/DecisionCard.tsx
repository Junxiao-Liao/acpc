import { ChevronLeft, ChevronRight, X } from 'lucide-react'
import type { ReactNode, RefObject } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { STRINGS } from '../../strings'

export type DecisionPlace = {
  headingRef: RefObject<HTMLHeadingElement | null>
  position: number
  total: number
  show: (position: number) => void
}

export const DECISION_BODY = 'min-h-0 overflow-y-auto overscroll-contain px-4 pt-3'

export function DecisionCard({
  place,
  heading,
  detail,
  dismiss,
  answers,
  form,
  children,
}: {
  place: DecisionPlace
  heading: string
  detail?: string
  dismiss?: { label: string; disabled: boolean; go: () => void }
  answers?: ReactNode
  form?: ReactNode
  children?: ReactNode
}) {
  const { headingRef, position, total, show } = place
  return (
    <>
      <header className="flex shrink-0 items-start gap-2 px-4 pt-3.5">
        <div className="min-w-0 flex-1">
          <h2
            ref={headingRef}
            tabIndex={-1}
            className="text-conversation leading-6 font-medium outline-none wrap-anywhere"
          >
            {heading}
          </h2>
          {detail !== undefined && detail !== '' && (
            <p className="text-text-secondary wrap-anywhere">{detail}</p>
          )}
        </div>
        <div className="-mt-0.5 -mr-1.5 flex shrink-0 items-center text-meta text-text-tertiary touch:-mt-2.5 touch:-mr-3">
          {total > 1 && (
            <>
              <IconButton
                icon={ChevronLeft}
                size="small"
                label={STRINGS.chat.decisions.previous}
                disabled={position === 0}
                onClick={() => show(position - 1)}
              />
              <span className="px-1 tabular-nums">
                {STRINGS.chat.decisions.position(position + 1, total)}
              </span>
              <IconButton
                icon={ChevronRight}
                size="small"
                label={STRINGS.chat.decisions.next}
                disabled={position === total - 1}
                onClick={() => show(position + 1)}
              />
            </>
          )}
          {dismiss !== undefined && (
            <IconButton
              icon={X}
              size="small"
              label={dismiss.label}
              disabled={dismiss.disabled}
              onClick={dismiss.go}
            />
          )}
        </div>
      </header>
      {children !== undefined && children !== false && (
        <div className={DECISION_BODY}>{children}</div>
      )}
      {form}
      {answers !== undefined && <div className="shrink-0 px-4 pt-3.5">{answers}</div>}
    </>
  )
}
