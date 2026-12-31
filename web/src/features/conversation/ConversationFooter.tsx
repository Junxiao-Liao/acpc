import { WifiOff } from 'lucide-react'

import { Icon } from '../../interface/Icon'
import type { DecidePermission } from '../decisions/approvals/ApprovalAnswers'
import { ApprovalCard } from '../decisions/approvals/ApprovalCard'
import { approvalHeading } from '../decisions/approvals/approvalText'
import type { PermissionCard } from '../decisions/approvals/permissions'
import { type Decision, DecisionDock } from '../decisions/DecisionDock'
import { QuestionCard } from '../decisions/questions/QuestionCard'
import type { FormRequest } from '../decisions/questions/questionFields'
import type { QuestionSource } from '../decisions/questions/useQuestionForm'
import { taskOfSwarm } from './boards/swarmCommand'
import { useConversationContext } from './ConversationContext'
import { COMPOSER_AREA_ID, Composer } from './composer/Composer'
import type { ComposerProps } from './composer/composerTypes'
import { WaitingMessages, type WithdrawMessage } from './composer/WaitingMessages'
import type { WaitingMessage } from './timeline/turnState'

type DecisionsOfConversation = {
  ready: boolean
  approvals: readonly PermissionCard[]
  forms: readonly FormRequest[]
  decide: DecidePermission
  questions: QuestionSource
  warnAboutSecrets: boolean
  focusDecisionId?: string | null
  onFocusConsumed?: () => void
}

function OfflineBar({ text }: { text: string }) {
  return (
    <p
      role="status"
      className="mx-auto mb-2 flex w-fit items-center gap-2 rounded-full bg-warning-soft px-3 py-1 text-meta text-warning"
    >
      <Icon icon={WifiOff} />
      {text}
    </p>
  )
}

export function ConversationFooter({
  decisions,
  waiting,
  withdraw,
  offline,
  composer,
}: {
  decisions: DecisionsOfConversation
  waiting: readonly WaitingMessage[]
  withdraw?: WithdrawMessage
  offline?: string
  composer: ComposerProps
}) {
  const { folder } = useConversationContext()
  const { approvals, forms } = decisions
  const cards: Decision[] = [
    ...forms.map((request) => ({
      id: request.id,
      announcement: request.message,
      card: (place: Parameters<Decision['card']>[0]) => (
        <QuestionCard
          key={request.id}
          request={request}
          place={place}
          source={decisions.questions}
          warnAboutSecrets={decisions.warnAboutSecrets}
        />
      ),
    })),
    ...approvals.map((card) => ({
      id: card.id,
      announcement: approvalHeading(card, folder),
      card: (place: Parameters<Decision['card']>[0]) => (
        <ApprovalCard key={card.id} card={card} place={place} decide={decisions.decide} />
      ),
    })),
  ]
  const edit = ({ text, research }: WaitingMessage) => {
    const kept = composer.draft.trim() === '' ? '' : `\n\n${composer.draft}`
    const task = composer.swarm === undefined ? null : taskOfSwarm(text)
    composer.setDraft(`${task ?? text}${kept}`)
    if (task !== null) composer.swarm?.choose(true)
    if (research !== undefined) composer.research?.restore(research)
    document.getElementById(COMPOSER_AREA_ID)?.focus()
  }
  return (
    <>
      {decisions.ready && (
        <DecisionDock
          decisions={cards}
          focusDecisionId={decisions.focusDecisionId}
          onFocusConsumed={decisions.onFocusConsumed}
        />
      )}
      {offline !== undefined && <OfflineBar text={offline} />}
      <WaitingMessages messages={waiting} withdraw={withdraw} onEdit={edit} />
      <Composer {...composer} resting={cards.length > 0} />
    </>
  )
}
