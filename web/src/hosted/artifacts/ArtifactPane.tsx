import { useEffect, useRef, useState } from 'react'

import { artifactDocument } from './artifactDocument'
import type { Artifact } from './artifacts'
import { useSheetDismiss } from '../../features/useSheetDismiss'
import { STRINGS } from '../../strings'

export function ArtifactPane({ artifact, onClose }: { artifact: Artifact; onClose: () => void }) {
  const closeRef = useRef<HTMLButtonElement>(null)
  useSheetDismiss(onClose, closeRef)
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
    <section className="artifact-pane" aria-label={STRINGS.chat.artifacts.previewTitle}>
      <header className="artifact-header">
        <h3>{artifact.label}</h3>
        <button ref={closeRef} type="button" className="quiet-button" onClick={onClose}>
          {STRINGS.chat.artifacts.closePreview}
        </button>
      </header>
      {artifact.kind === 'text' ? (
        <pre className="artifact-source">
          <code>{artifact.body}</code>
        </pre>
      ) : (
        <iframe title={artifact.label} sandbox="" referrerPolicy="no-referrer" srcDoc={document_} />
      )}
    </section>
  )
}
