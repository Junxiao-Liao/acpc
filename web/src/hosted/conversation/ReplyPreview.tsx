import { Markdown } from '../../features/conversation/transcript/Markdown'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { AttemptPreview } from '../types'

const FINISHED = new Set(['failed', 'unknown'])

export function ReplyPreview({ preview }: { preview: AttemptPreview | null }) {
  if (preview === null || preview.status === 'idle' || preview.status === 'saved') return null
  const finished = FINISHED.has(preview.status)
  return (
    <section aria-label={STRINGS.chat.conversation.unsavedReplyPreview}>
      {typeof preview.text === 'string' && preview.text !== '' && (
        <Markdown source={preview.text} />
      )}
      <p className="mt-2 flex items-center gap-2 text-text-tertiary">
        <StatusDot state={finished ? 'failed' : 'working'} />
        {STRINGS.chat.conversation.attemptStatus(preview.status)}
      </p>
    </section>
  )
}
