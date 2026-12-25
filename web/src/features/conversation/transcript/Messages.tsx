import { FileCode2 } from 'lucide-react'
import { memo, useMemo } from 'react'

import { type Artifact, extractArtifacts } from '../../../hosted/artifacts/artifacts'
import { Button } from '../../../interface/actions/Button'
import { STRINGS } from '../../../strings'
import { Markdown } from './Markdown'

export function UserMessage({ text }: { text: string }) {
  return (
    <div className="mb-6 flex justify-end">
      <span className="sr-only">{STRINGS.chat.transcript.you}</span>
      <p className="max-w-[85%] rounded-bubble bg-surface-hover px-4 py-2.5 text-conversation wrap-anywhere whitespace-pre-wrap md:max-w-[80%]">
        {text}
      </p>
    </div>
  )
}

export const AgentMessage = memo(function AgentMessage({
  id,
  text,
  actor,
  onPreview,
}: {
  id: number
  text: string
  actor?: string
  onPreview?: (artifact: Artifact) => void
}) {
  const artifacts = useMemo(() => extractArtifacts(id, text), [id, text])
  return (
    <div className="mb-6">
      {actor === undefined ? (
        <span className="sr-only">{STRINGS.chat.transcript.agent}</span>
      ) : (
        <div className="mb-1 text-meta text-text-tertiary">{actor}</div>
      )}
      <Markdown source={text} />
      {artifacts.length > 0 && onPreview !== undefined && (
        <div className="mt-3 flex flex-wrap gap-2">
          {artifacts.map((artifact) => (
            <Button
              key={artifact.id}
              size="small"
              icon={FileCode2}
              onClick={() => onPreview(artifact)}
            >
              {STRINGS.chat.transcript.previewLabel(artifact.label)}
            </Button>
          ))}
        </div>
      )}
    </div>
  )
})
