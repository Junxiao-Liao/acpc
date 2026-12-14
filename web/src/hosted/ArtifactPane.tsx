import { useMemo, useRef } from 'react'

import { artifactDocument } from './artifactDocument'
import type { Artifact } from './artifacts'
import { useSheetDismiss } from '../features/useSheetDismiss'

export function ArtifactPane({ artifact, onClose }: { artifact: Artifact; onClose: () => void }) {
  const closeRef = useRef<HTMLButtonElement>(null)
  useSheetDismiss(onClose, closeRef)
  const document_ = useMemo(
    () => (artifact.kind === 'text' ? null : artifactDocument(artifact)),
    [artifact],
  )
  return (
    <section className="artifact-pane" aria-label="Artifact preview">
      <header className="artifact-header">
        <h3>{artifact.label}</h3>
        <button ref={closeRef} type="button" className="quiet-button" onClick={onClose}>
          Close preview
        </button>
      </header>
      {artifact.kind === 'text' ? (
        <pre className="artifact-source">
          <code>{artifact.body}</code>
        </pre>
      ) : (
        <iframe title={artifact.label} sandbox="" referrerPolicy="no-referrer" srcDoc={document_ ?? ''} />
      )}
    </section>
  )
}
