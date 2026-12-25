import { FailureCard } from '../../features/conversation/transcript/FailureCard'
import { AgentMessage } from '../../features/conversation/transcript/Messages'
import { STRINGS } from '../../strings'
import type { AttemptPreview } from '../types'

const ENDED = new Set<AttemptPreview['status']>(['failed', 'unknown'])

export function PreviewedReply({
  preview,
  asked,
}: {
  preview: AttemptPreview | null
  asked?: string
}) {
  if (preview === null || preview.status === 'idle' || preview.status === 'saved') return null
  const ended = ENDED.has(preview.status)
  const text = preview.text ?? ''
  return (
    <section
      aria-label={STRINGS.chat.conversation.unsavedReplyPreview}
      className="mt-3 flex flex-col gap-3"
    >
      {text !== '' && <AgentMessage text={text} growing={!ended} />}
      {ended ? (
        <FailureCard
          title={STRINGS.chat.conversation.attemptStatus(preview.status)}
          reason={preview.error ?? undefined}
          asked={asked}
          latest
        />
      ) : (
        <p role="status" className="flex h-8 animate-shimmer items-center text-text-tertiary">
          {STRINGS.chat.conversation.attemptStatus(preview.status)}
        </p>
      )}
    </section>
  )
}
