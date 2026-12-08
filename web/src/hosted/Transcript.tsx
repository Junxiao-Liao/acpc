import { useMemo } from 'react'

import type { Artifact } from './artifacts'
import { extractArtifacts } from './artifacts'
import type { Bubble } from './transcript'
import { projectTranscript } from './transcript'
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
  const bubbles = projectTranscript(events)
  if (bubbles.length === 0) {
    return <div className="transcript-empty">No notes yet. Start the conversation below.</div>
  }
  return (
    <ol className="transcript" aria-label="Transcript">
      {bubbles.map((bubble) =>
        bubble.role === 'Agent' ? (
          <AgentBubble key={bubble.id} bubble={bubble} onPreview={onPreview} />
        ) : (
          <li key={bubble.id} className="bubble bubble-you">
            <span className="bubble-role">{bubble.role}</span>
            <p className="bubble-text">{bubble.text}</p>
          </li>
        ),
      )}
    </ol>
  )
}
