import { Skeleton } from '../../interface/feedback/Skeleton'
import { STRINGS } from '../../strings'
import { ConversationFrame } from './ConversationFrame'

export function LoadingConversation() {
  return (
    <div role="status" className="flex flex-col gap-3 pt-6">
      <span className="sr-only">{STRINGS.frame.loading}</span>
      <Skeleton className="mb-5 h-11 w-3/5 self-end rounded-bubble" />
      <Skeleton className="h-4 w-11/12" />
      <Skeleton className="h-4 w-full" />
      <Skeleton className="h-4 w-2/3" />
    </div>
  )
}

export function LoadingConversationPage({ title }: { title: string }) {
  return (
    <ConversationFrame
      label={STRINGS.chat.conversation.conversation}
      title={title}
      footer={<Skeleton className="h-26 rounded-composer" />}
    >
      <LoadingConversation />
    </ConversationFrame>
  )
}
