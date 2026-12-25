import { type ReactNode, useRef } from 'react'

import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import { DecisionCard, type DecisionPlace } from './DecisionCard'
import { useCardKeys } from './useCardKeys'
import { useShownDecision } from './useShownDecision'

export type Decision = {
  id: string
  announcement: string
  card: (place: DecisionPlace) => ReactNode
}

const TEXT = STRINGS.chat.decisions

export function DecisionDock({
  decisions,
  focusDecisionId = null,
  onFocusConsumed,
}: {
  decisions: readonly Decision[]
  focusDecisionId?: string | null
  onFocusConsumed?: () => void
}) {
  const headingRef = useRef<HTMLHeadingElement>(null)
  const { position, answered, showOthers, show } = useShownDecision({
    ids: decisions.map(({ id }) => id),
    focusDecisionId,
    headingRef,
    onFocusConsumed,
  })
  const shown = answered ? undefined : decisions[position]
  const keys = useCardKeys(shown?.id)
  const place = { headingRef, position, total: decisions.length, show }
  return (
    <>
      <p aria-live="assertive" className="sr-only">
        {shown !== undefined &&
          `${TEXT.pendingDecisions}${STRINGS.common.separators.colon}${shown.announcement}`}
      </p>
      {(answered || shown !== undefined) && (
        <section
          aria-label={TEXT.pendingDecisions}
          className="mb-2.5 flex max-h-[min(36rem,62dvh)] flex-col rounded-composer border border-border-strong bg-surface pb-4 shadow-composer"
          {...keys}
        >
          {shown?.card(place)}
          {answered && (
            <DecisionCard
              place={{ ...place, total: 0 }}
              heading={TEXT.noLongerPending}
              answers={
                decisions.length > 0 && (
                  <Button onClick={showOthers}>{TEXT.showOtherPending}</Button>
                )
              }
            />
          )}
        </section>
      )}
    </>
  )
}
