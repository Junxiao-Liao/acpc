import { memo, useMemo } from 'react'

import { extractArtifacts } from '../../hosted/artifacts'
import type { Artifact } from '../../hosted/artifacts'
import { TranscriptActivity } from '../../hosted/TranscriptActivity'
import { projectTranscript } from '../../hosted/transcriptProjection'
import type { TranscriptItem } from '../../hosted/transcriptProjection'
import type { Activity } from '../../hosted/activityProjection'
import type { SessionEvent } from './types'
import type { TimelineRow } from './timeline'
import { Markdown } from './Markdown'

const AgentRow = memo(function AgentRow({ id, text, onPreview }: { id: number; text: string; onPreview?: (artifact: Artifact) => void }) {
  const artifacts = useMemo(() => extractArtifacts(id, text), [id, text])
  return (
    <li className="desk-row desk-row-agent">
      <div className="row-meta">Agent</div>
      <Markdown source={text} />
      {artifacts.length > 0 && onPreview !== undefined && (
        <div className="artifact-actions">
          {artifacts.map((artifact) => (
            <button key={artifact.id} type="button" className="quiet-button artifact-button" onClick={() => onPreview(artifact)}>
              Preview {artifact.label}
            </button>
          ))}
        </div>
      )}
    </li>
  )
})

function collapsedTool(activity: TranscriptItem): boolean {
  return activity.kind === 'tool' && activity.status === 'Completed' && activity.tone === 'neutral'
}

export function Transcript({ events, rows, onPreview }: { events: SessionEvent[]; rows?: readonly TimelineRow[]; onPreview?: (artifact: Artifact) => void }) {
  const items: TranscriptItem[] = useMemo(() => rows === undefined
    ? projectTranscript(events)
    : rows.flatMap<TranscriptItem>((row) => {
        if (row.kind === 'prompt') return [{ id: row.firstSeq, kind: 'message' as const, role: 'You' as const, text: row.text }]
        if (row.kind === 'message') return row.text === '' ? [] : [{ id: row.firstSeq, kind: 'message' as const, role: 'Agent' as const, text: row.text }]
        return [row.activity]
      }), [events, rows])
  if (items.length === 0) {
    return (
      <ol className="transcript" aria-label="Transcript">
        <li className="transcript-empty">No notes yet. Start the conversation below.</li>
      </ol>
    )
  }
  const chunks: Array<{ key: string; item?: TranscriptItem; tools?: Activity[] }> = []
  for (const item of items) {
    if (!collapsedTool(item) || item.kind === 'message') {
      chunks.push({ key: `item-${item.id}`, item })
      continue
    }
    const previous = chunks[chunks.length - 1]
    if (previous?.tools !== undefined) previous.tools.push(item)
    else chunks.push({ key: `tools-${item.id}`, tools: [item] })
  }
  const renderItem = (item: TranscriptItem) => {
    if (item.kind !== 'message') return <TranscriptActivity key={item.id} activity={item} />
    if (item.role === 'Agent') return <AgentRow key={item.id} id={item.id} text={item.text} onPreview={onPreview} />
    return (
      <li key={item.id} className="desk-row desk-row-user">
        <div className="row-meta">You</div>
        <p className="user-text">{item.text}</p>
      </li>
    )
  }
  return (
    <ol className="transcript" aria-label="Transcript">
      {chunks.map((chunk) => {
        if (chunk.item !== undefined) return renderItem(chunk.item)
        const tools = chunk.tools ?? []
        return (
          <li key={chunk.key} className="collapsed-tools">
            <details>
              <summary>{tools.length} completed tool{tools.length === 1 ? '' : 's'}</summary>
              <ol className="collapsed-tool-list">
                {tools.map((tool) => <TranscriptActivity key={tool.id} activity={tool} />)}
              </ol>
            </details>
          </li>
        )
      })}
    </ol>
  )
}
