import type { ReactNode, RefObject } from 'react'

import type { Artifact } from '../../hosted/artifacts/artifacts'
import { STRINGS } from '../../strings'
import { ReadingPane } from './ReadingPane'
import { Transcript } from './Transcript'
import type { TimelineRow } from './timeline'
import type { SessionEvent } from './types'
import type { WorkerNode } from './workers'

type ConversationShellProps = {
  title: string
  label: string
  attention?: ReactNode
  actions?: ReactNode
  scrollRef: RefObject<HTMLDivElement | null>
  onScroll: () => void
  inspector?: ReactNode
  footer?: ReactNode
  history?: ReactNode
  events: SessionEvent[]
  rows?: readonly TimelineRow[]
  workers: readonly WorkerNode[]
  onOpenWorker: (workerId: string) => void
  onPreview: (artifact: Artifact) => void
  afterTranscript?: ReactNode
  showJump: boolean
  atLatest: boolean
  onJump: () => void
}

export function ConversationShell({
  title,
  label,
  attention,
  actions,
  scrollRef,
  onScroll,
  inspector,
  footer,
  history,
  events,
  rows,
  workers,
  onOpenWorker,
  onPreview,
  afterTranscript,
  showJump,
  atLatest,
  onJump,
}: ConversationShellProps) {
  return (
    <ReadingPane
      title={title}
      label={label}
      attention={attention}
      actions={actions}
      scrollRef={scrollRef}
      onScroll={onScroll}
      inspector={inspector}
      footer={footer}
    >
      {history}
      <Transcript
        events={events}
        rows={rows}
        workers={workers}
        onOpenWorker={onOpenWorker}
        onPreview={onPreview}
      />
      {afterTranscript}
      {(showJump || !atLatest) && (
        <button type="button" className="jump-latest" onClick={onJump}>
          {atLatest ? STRINGS.chat.history.jumpToLatest : STRINGS.chat.history.returnToLatest}
        </button>
      )}
    </ReadingPane>
  )
}
