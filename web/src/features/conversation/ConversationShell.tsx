import type { ReactNode } from 'react'

import type { Artifact } from '../../hosted/artifacts/artifacts'
import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import { ConversationFrame, type ConversationFrameProps } from './ConversationFrame'
import { LoadingConversation } from './LoadingConversation'
import { Transcript } from './transcript/Transcript'
import type { TimelineRow } from './transcript/timeline'
import type { SessionEvent } from './types'
import type { WorkerNode } from './workers'

type ConversationShellProps = Omit<ConversationFrameProps, 'children' | 'label'> & {
  loading: boolean
  older?: { loading: boolean; load: () => void }
  historyStart?: string
  events: SessionEvent[]
  rows?: readonly TimelineRow[]
  workers: readonly WorkerNode[]
  onOpenWorker: (workerId: string) => void
  onPreview: (artifact: Artifact) => void
  afterTranscript?: ReactNode
}

export function ConversationShell({
  loading,
  older,
  historyStart,
  events,
  rows,
  workers,
  onOpenWorker,
  onPreview,
  afterTranscript,
  ...frame
}: ConversationShellProps) {
  return (
    <ConversationFrame {...frame} label={STRINGS.chat.conversation.conversation}>
      {older !== undefined && (
        <div className="flex justify-center pb-4">
          <Button variant="ghost" size="small" working={older.loading} onClick={older.load}>
            {STRINGS.chat.history.loadOlder}
          </Button>
        </div>
      )}
      {historyStart !== undefined && (
        <p className="pb-4 text-center text-note text-text-tertiary">{historyStart}</p>
      )}
      {loading ? (
        <LoadingConversation />
      ) : (
        <Transcript
          events={events}
          rows={rows}
          workers={workers}
          onOpenWorker={onOpenWorker}
          onPreview={onPreview}
        />
      )}
      {afterTranscript}
    </ConversationFrame>
  )
}
