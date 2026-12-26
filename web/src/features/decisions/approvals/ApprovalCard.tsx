import { joinParts, STRINGS } from '../../../strings'
import { useConversationContext } from '../../conversation/ConversationContext'
import { OutputBlock } from '../../conversation/steps/OutputBlock'
import { hasStepDetail, StepDetail } from '../../conversation/steps/StepDetail'
import type { ToolCall } from '../../conversation/timeline/toolCall'
import { record } from '../../conversation/timeline/values'
import { DecisionCard, type DecisionPlace } from '../DecisionCard'
import { ApprovalAnswers, type DecidePermission, usePermissionDecision } from './ApprovalAnswers'
import { approvalHeading, approvalNote, askedAddress } from './approvalText'
import type { PermissionCard } from './permissions'

function besideAddress(call: ToolCall, address: string): ToolCall {
  const others = Object.entries(record(call.input) ?? {}).filter(([, value]) => value !== address)
  return { ...call, input: Object.fromEntries(others) }
}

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
  const call = address === undefined ? card.call : besideAddress(card.call, address)
  const detailed = hasStepDetail(call)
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
      {(address !== undefined || detailed) && (
        <div className="flex flex-col gap-2">
          {address !== undefined && (
            <OutputBlock label={STRINGS.steps.address} text={address} whole />
          )}
          {detailed && <StepDetail call={call} whole />}
        </div>
      )}
    </DecisionCard>
  )
}
