import { useEffect, useState } from 'react'
import { SidePanel } from '../../features/frame/SidePanel'
import { CopyButton } from '../../interface/actions/CopyButton'
import { STRINGS } from '../../strings'
import { artifactDocument } from './artifactDocument'
import type { Artifact } from './artifacts'

export function ArtifactPane({ artifact, onClose }: { artifact: Artifact; onClose: () => void }) {
  const [document_, setDocument] = useState('')
  useEffect(() => {
    let cancelled = false
    if (artifact.kind === 'text') {
      setDocument('')
      return
    }
    void artifactDocument(artifact).then((rendered) => {
      if (!cancelled) setDocument(rendered)
    })
    return () => {
      cancelled = true
    }
  }, [artifact])
  return (
    <SidePanel
      label={STRINGS.chat.artifacts.previewTitle}
      title={artifact.label}
      actions={<CopyButton text={artifact.body} />}
      onClose={onClose}
    >
      {artifact.kind === 'text' ? (
        <pre className="p-4 font-mono text-meta whitespace-pre-wrap wrap-anywhere">
          <code>{artifact.body}</code>
        </pre>
      ) : (
        <iframe
          title={artifact.label}
          sandbox=""
          referrerPolicy="no-referrer"
          srcDoc={document_}
          className="size-full bg-white"
        />
      )}
    </SidePanel>
  )
}
