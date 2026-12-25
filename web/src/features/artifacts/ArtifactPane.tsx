import { Download } from 'lucide-react'
import { useEffect, useState } from 'react'
import { CopyButton } from '../../interface/actions/CopyButton'
import { IconButton } from '../../interface/actions/IconButton'
import { Spinner } from '../../interface/feedback/Spinner'
import { Tabs } from '../../interface/layout/Tabs'
import { saveFile } from '../../interface/saveFile'
import { STRINGS } from '../../strings'
import { HighlightedCode } from '../conversation/markdown/HighlightedCode'
import { PanelPage } from '../frame/SidePanel'
import { artifactDocument } from './artifactDocument'
import type { Artifact } from './artifacts'

const TEXT = STRINGS.chat.artifacts

function Source({ artifact }: { artifact: Artifact }) {
  const language = artifact.kind === 'text' ? '' : artifact.kind
  return (
    <pre className="p-4 font-mono text-meta whitespace-pre-wrap wrap-anywhere">
      <HighlightedCode language={language} text={artifact.body} />
    </pre>
  )
}

function Loading() {
  return (
    <div role="status" className="flex h-full items-center justify-center text-text-tertiary">
      <Spinner />
      <span className="sr-only">{STRINGS.frame.loading}</span>
    </div>
  )
}

function PreviewTabs({ artifact }: { artifact: Artifact }) {
  const [page, setPage] = useState<string | null>(null)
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
    <div className="flex h-full flex-col">
      <Tabs
        label={artifact.label}
        tabs={[
          {
            value: 'preview',
            label: TEXT.preview,
            content:
              page === null ? (
                <Loading />
              ) : (
                <iframe
                  title={artifact.label}
                  sandbox=""
                  referrerPolicy="no-referrer"
                  srcDoc={page}
                  className="block size-full bg-canvas"
                />
              ),
          },
          { value: 'source', label: TEXT.source, content: <Source artifact={artifact} /> },
        ]}
      />
    </div>
  )
}

export function ArtifactPane({ artifact, onClose }: { artifact: Artifact; onClose: () => void }) {
  return (
    <PanelPage
      title={artifact.label}
      actions={
        <>
          <CopyButton size="medium" text={artifact.body} />
          <IconButton
            icon={Download}
            label={STRINGS.common.actions.download}
            onClick={() => saveFile(artifact.fileName, artifact.body, 'text/plain')}
          />
        </>
      }
      onClose={onClose}
    >
      {artifact.kind === 'text' ? (
        <Source artifact={artifact} />
      ) : (
        <PreviewTabs key={artifact.label} artifact={artifact} />
      )}
    </PanelPage>
  )
}
