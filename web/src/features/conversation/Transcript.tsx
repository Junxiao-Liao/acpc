import { memo, useMemo, useState } from 'react'
import type { ReactNode } from 'react'

import { extractArtifacts } from '../../hosted/artifacts/artifacts'
import type { Artifact } from '../../hosted/artifacts/artifacts'
import { TranscriptActivity } from '../../hosted/conversation/TranscriptActivity'
import { projectTranscript } from '../../hosted/projection/transcriptProjection'
import type { TranscriptItem } from '../../hosted/projection/transcriptProjection'
import type { Activity } from '../../hosted/projection/activityProjection'
import type { SessionEvent } from './types'
import type { TimelineRow } from './timeline'
import type { WorkerNode } from './workers'
import { Markdown } from './Markdown'
import { STRINGS } from '../../strings'

const ActivityRow = memo(TranscriptActivity)

const AgentRow = memo(function AgentRow({ id, text, actor, onPreview }: { id: number; text: string; actor?: string; onPreview?: (artifact: Artifact) => void }) {
  const artifacts = useMemo(() => extractArtifacts(id, text), [id, text])
  return (
    <li className="desk-row desk-row-agent">
      <div className="row-meta">{actor ?? STRINGS.chat.transcript.agent}</div>
      <Markdown source={text} />
      {artifacts.length > 0 && onPreview !== undefined && (
        <div className="artifact-actions">
          {artifacts.map((artifact) => (
            <button key={artifact.id} type="button" className="quiet-button artifact-button" onClick={() => onPreview(artifact)}>
              {STRINGS.chat.transcript.previewLabel(artifact.label)}
            </button>
          ))}
        </div>
      )}
    </li>
  )
})


function HiddenWorkerAnchors({ hidden, renderItem }: { hidden: Activity[]; renderItem: (item: TranscriptItem) => ReactNode }) {
  const [open, setOpen] = useState(false)
  return (
    <details className="worker-anchor-more" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{STRINGS.chat.transcript.hiddenWorkers(hidden.length)}</summary>
      {open && <ol className="worker-anchor-list">{hidden.map(renderItem)}</ol>}
    </details>
  )
}

function quietTool(activity: TranscriptItem): boolean {
  return activity.kind === 'tool' && /read|search|lookup|think|thought/i.test(`${activity.name ?? ''} ${activity.title ?? ''}`)
}

function collapsedTool(activity: TranscriptItem): boolean {
  return activity.kind === 'tool' && quietTool(activity) && activity.status === STRINGS.common.status.completed && activity.tone === 'neutral'
}

export function Transcript({ events, rows, workers = [], onOpenWorker, onPreview }: { events: SessionEvent[]; rows?: readonly TimelineRow[]; workers?: readonly WorkerNode[]; onOpenWorker?: (workerId: string) => void; onPreview?: (artifact: Artifact) => void }) {
  const workerById = useMemo(() => new Map(workers.map((worker) => [worker.id, worker])), [workers])
  const rowItems = useMemo(() => rows?.flatMap<TranscriptItem>((row) => {
    if (row.kind === 'prompt') return [{ id: row.firstSeq, kind: 'message' as const, role: STRINGS.chat.transcript.you, text: row.text }]
    if (row.kind === 'message') return row.text === '' ? [] : [{ id: row.firstSeq, kind: 'message' as const, role: STRINGS.chat.transcript.agent, text: row.text, ...(row.actor !== undefined ? { actor: row.actor } : {}) }]
    return [row.activity]
  }), [rows])
  const fallbackItems = useMemo(() => rows === undefined ? projectTranscript(events) : [], [events, rows])
  const items: TranscriptItem[] = rowItems ?? fallbackItems
  const chunks = useMemo(() => {
    const grouped: Array<{ key: string; item?: TranscriptItem; tools?: Activity[]; workers?: Activity[] }> = []
    for (const item of items) {
      if (item.kind !== 'message' && item.kind === 'worker') {
        const previous = grouped[grouped.length - 1]
        if (previous?.workers !== undefined) previous.workers.push(item)
        else grouped.push({ key: `workers-${item.id}`, workers: [item] })
        continue
      }
      if (!collapsedTool(item) || item.kind === 'message') {
        grouped.push({ key: `item-${item.id}`, item })
        continue
      }
      const previous = grouped[grouped.length - 1]
      if (previous?.tools !== undefined) previous.tools.push(item)
      else grouped.push({ key: `tools-${item.id}`, tools: [item] })
    }
    return grouped
  }, [items])
  if (items.length === 0) {
    return (
      <ol className="transcript" aria-label={STRINGS.chat.transcript.label}>
        <li className="transcript-empty">{STRINGS.chat.transcript.empty}</li>
      </ol>
    )
  }
  const renderItem = (item: TranscriptItem) => {
    if (item.kind !== 'message') {
      return <ActivityRow key={item.id} activity={item} worker={item.workerId === undefined ? undefined : workerById.get(item.workerId)} onOpenWorker={onOpenWorker} />
    }
    if (item.role === STRINGS.chat.transcript.agent) return <AgentRow key={item.id} id={item.id} text={item.text} actor={item.actor} onPreview={onPreview} />
    return (
      <li key={item.id} className="desk-row desk-row-user">
        <div className="row-meta">{STRINGS.chat.transcript.you}</div>
        <p className="user-text">{item.text}</p>
      </li>
    )
  }
  return (
    <ol className="transcript" aria-label={STRINGS.chat.transcript.label}>
      {chunks.map((chunk) => {
        if (chunk.item !== undefined) return renderItem(chunk.item)
        if (chunk.workers !== undefined) {
          const rank = (activity: Activity) => {
            const worker = activity.workerId === undefined ? undefined : workerById.get(activity.workerId)
            const needsApproval = worker !== undefined && worker.approvalIds.length > 0
            return needsApproval || activity.tone === 'failed' || activity.tone === 'cancelled' ? 0 : activity.tone === 'active' ? 1 : 2
          }
          const ordered = [...chunk.workers].sort((a, b) => rank(a) - rank(b) || a.id - b.id)
          const visible = ordered.slice(0, 4)
          const hidden = ordered.slice(4)
          return (
            <li key={chunk.key} className="worker-anchor-batch">
              <ol className="worker-anchor-list">
                {visible.map(renderItem)}
              </ol>
              {hidden.length > 0 && <HiddenWorkerAnchors hidden={hidden} renderItem={renderItem} />}
            </li>
          )
        }
        const tools = chunk.tools ?? []
        const researchOnly = tools.every((tool) => quietTool(tool))
        return (
          <li key={chunk.key} className="collapsed-tools">
            <details>
              <summary>{STRINGS.chat.transcript.collapsedTools(tools.length, researchOnly)}</summary>
              <ol className="collapsed-tool-list">
                {tools.map((tool) => <ActivityRow key={tool.id} activity={tool} />)}
              </ol>
            </details>
          </li>
        )
      })}
    </ol>
  )
}
