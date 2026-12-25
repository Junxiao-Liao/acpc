import { useEffect, useState } from 'react'
import { PanelPage } from '../../features/frame/SidePanel'
import { CopyButton } from '../../interface/actions/CopyButton'
import { Tabs } from '../../interface/layout/Tabs'
import { STRINGS } from '../../strings'
import { artifactDocument } from './artifactDocument'
import type { Artifact } from './artifacts'

function Source({ text }: { text: string }) {
  return (
    <pre className="p-4 font-mono text-meta whitespace-pre-wrap wrap-anywhere">
      <code>{text}</code>
    </pre>
  )
}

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
    <PanelPage
      title={artifact.label}
      actions={<CopyButton text={artifact.body} />}
      onClose={onClose}
    >
      {artifact.kind === 'text' ? (
        <Source text={artifact.body} />
      ) : (
        <div className="flex h-full flex-col">
          <Tabs
            key={artifact.label}
            label={STRINGS.chat.artifacts.previewTitle}
            tabs={[
              {
                value: 'preview',
                label: STRINGS.chat.artifacts.preview,
                content: (
                  <iframe
                    title={artifact.label}
                    sandbox=""
                    referrerPolicy="no-referrer"
                    srcDoc={document_}
                    className="block size-full bg-white"
                  />
                ),
              },
              {
                value: 'source',
                label: STRINGS.chat.artifacts.source,
                content: <Source text={artifact.body} />,
              },
            ]}
          />
        </div>
      )}
    </PanelPage>
  )
}
