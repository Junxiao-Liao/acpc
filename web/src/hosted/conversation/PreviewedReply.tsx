import { useConversationContext } from '../../features/conversation/ConversationContext'
import { FailureCard } from '../../features/conversation/transcript/FailureCard'
import { AgentMessage, UserMessage } from '../../features/conversation/transcript/Messages'
import { STRINGS } from '../../strings'
import type { AttemptPreview } from '../types'
import { showsResearch } from './state/researchPreview'
import { isRunning } from './state/stream/attemptPreview'

const FAILED = new Set<AttemptPreview['status']>(['failed', 'unknown'])

export function PreviewedReply({ preview }: { preview: AttemptPreview | null }) {
  const { turn } = useConversationContext()
  if (preview === null) return null
  const { status, prompt, text } = preview
  const running = isRunning(preview)
  const inTranscript = showsResearch(preview)
  if (inTranscript && status === 'generating') return null
  return (
    <section
      aria-label={STRINGS.chat.conversation.unsavedReplyPreview}
      className="mt-7 flex flex-col gap-3"
    >
      {prompt && !inTranscript && <UserMessage text={prompt} />}
      {text && <AgentMessage text={text} growing={running} />}
      {FAILED.has(status) && (
        <FailureCard
          title={STRINGS.chat.conversation.attemptStatus(status)}
          reason={preview.error ?? undefined}
          asked={prompt ?? undefined}
          askedResearch={preview.research}
          latest
        />
      )}
      {running && (
        <p role="status" className="flex h-8 animate-shimmer items-center text-text-tertiary">
          {turn?.stopping
            ? STRINGS.chat.turnControls.stoppingReply
            : status === 'waiting'
              ? STRINGS.chat.conversation.waitingInLine(preview.waiting_behind)
              : STRINGS.chat.conversation.attemptStatus(status)}
        </p>
      )}
    </section>
  )
}
