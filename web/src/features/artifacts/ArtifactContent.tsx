import { useEffect, useState } from 'react'

import { classNames } from '../../interface/classNames'
import { Tabs } from '../../interface/layout/Tabs'
import { STRINGS } from '../../strings'
import { HighlightedCode } from '../conversation/markdown/HighlightedCode'
import { artifactDocument } from './artifactDocument'
import type { Artifact } from './artifacts'
import { LoadingArtifact } from './LoadingArtifact'

const TEXT = STRINGS.chat.artifacts

function Source({ artifact }: { artifact: Artifact }) {
  const language = artifact.kind === 'text' ? '' : artifact.kind
  return (
    <pre className="p-4 font-mono text-meta whitespace-pre-wrap wrap-anywhere">
      <HighlightedCode language={language} text={artifact.body} />
    </pre>
  )
}

function Preview({ artifact }: { artifact: Artifact }) {
  const [page, setPage] = useState<string | null>(null)
  const [drawn, setDrawn] = useState(false)
  useEffect(() => {
    let cancelled = false
    void artifactDocument(artifact).then((rendered) => {
      if (!cancelled) setPage(rendered)
    })
    return () => {
      cancelled = true
    }
  }, [artifact])
  return (
    <div className="relative h-full">
      {!drawn && <LoadingArtifact />}
      {page !== null && (
        <iframe
          title={artifact.label}
          sandbox=""
          referrerPolicy="no-referrer"
          srcDoc={page}
          onLoad={() => setDrawn(true)}
          className={classNames(
            'absolute inset-0 block size-full bg-canvas',
            !drawn && 'invisible',
          )}
        />
      )}
    </div>
  )
}

export function ArtifactContent({ artifact }: { artifact: Artifact }) {
  if (artifact.kind === 'text') return <Source artifact={artifact} />
  return (
    <div className="flex h-full flex-col">
      <Tabs
        label={artifact.label}
        tabs={[
          { value: 'preview', label: TEXT.preview, content: <Preview artifact={artifact} /> },
          { value: 'source', label: TEXT.source, content: <Source artifact={artifact} /> },
        ]}
      />
    </div>
  )
}
