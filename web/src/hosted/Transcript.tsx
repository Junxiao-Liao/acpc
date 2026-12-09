import { useMemo } from 'react'

import type { Artifact } from './artifacts'
import { extractArtifacts } from './artifacts'
import type { Bubble } from './transcriptProjection'
import { projectTranscript } from './transcriptProjection'
import { TranscriptActivity } from './TranscriptActivity'
import type { SessionEvent } from './types'

function AgentBubble({ bubble, onPreview }: { bubble: Bubble; onPreview: (artifact: Artifact) => void }) {
  const artifacts = useMemo(() => extractArtifacts(bubble.id, bubble.text), [bubble.id, bubble.text])
  return (
    <li className="bubble bubble-agent">
      <span className="bubble-role">{bubble.role}</span>
      <p className="bubble-text">{bubble.text}</p>
      {artifacts.length > 0 && (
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
}

export function Transcript({ events, onPreview }: { events: SessionEvent[]; onPreview: (artifact: Artifact) => void }) {
  const items = projectTranscript(events)
  if (items.length === 0) {
    return <div className="transcript-empty">No notes yet. Start the conversation below.</div>
  }
  return (
    <ol className="transcript" aria-label="Transcript">
      {items.map((item) =>
        item.kind !== 'message' ? (
          <TranscriptActivity key={item.id} activity={item} />
        ) : item.role === 'Agent' ? (
          <AgentBubble key={item.id} bubble={item} onPreview={onPreview} />
        ) : (
          <li key={item.id} className="bubble bubble-you">
            <span className="bubble-role">{item.role}</span>
            <p className="bubble-text">{item.text}</p>
          </li>
        ),
      )}
    </ol>
  )
}
