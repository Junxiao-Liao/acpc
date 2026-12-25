import { joinParts, STRINGS } from '../../strings'
import { useConversationContext } from '../conversation/ConversationContext'
import { hasStepDetail, StepDetail } from '../conversation/steps/StepDetail'
import { ApprovalAnswers, type DecidePermission, usePermissionDecision } from './ApprovalAnswers'
import { approvalHeading, approvalNote, headingSaysAll } from './approvalText'
import { DecisionCard, type DecisionPlace } from './DecisionCard'
import type { PermissionCard } from './permissions'

export function ApprovalCard({
  card,
  place,
  decide,
}: {
  card: PermissionCard
  place: DecisionPlace
  decide: DecidePermission
}) {
  const { folder } = useConversationContext()
  const { busy, choose } = usePermissionDecision(card.id, decide)
  const heading = approvalHeading(card, folder)
  return (
    <DecisionCard
      place={place}
      heading={heading}
      detail={joinParts([card.origin, approvalNote(card, heading)])}
      dismiss={{
        label: STRINGS.chat.permission.cancelRequest,
        disabled: busy,
        go: () => choose('cancel'),
      }}
      answers={<ApprovalAnswers card={card} busy={busy} choose={choose} />}
    >
      {hasStepDetail(card.call) && !headingSaysAll(card, heading) && (
        <StepDetail call={card.call} whole />
      )}
    </DecisionCard>
  )
}
