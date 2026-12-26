import { joinParts, STRINGS } from '../../../strings'
import { useConversationContext } from '../../conversation/ConversationContext'
import { DecisionCard, type DecisionPlace } from '../DecisionCard'
import { ApprovalAnswers, type DecidePermission, usePermissionDecision } from './ApprovalAnswers'
import { ApprovalContents } from './ApprovalContents'
import { approvalHeading, approvalNotes, askedAddress, contentBesideHeading } from './approvalText'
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
  const address = askedAddress(card)
  const content = contentBesideHeading(card, heading, folder)
  return (
    <DecisionCard
      place={place}
      heading={heading}
      detail={joinParts([card.origin, ...approvalNotes(card, heading, folder)])}
      dismiss={{
        label: STRINGS.chat.permission.cancelRequest,
        disabled: busy,
        go: () => choose('cancel'),
      }}
      answers={<ApprovalAnswers card={card} busy={busy} choose={choose} />}
    >
      {(address !== undefined || content.length > 0) && (
        <ApprovalContents content={content} address={address} folder={folder} />
      )}
    </DecisionCard>
  )
}
