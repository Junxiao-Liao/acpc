import { Download } from 'lucide-react'
import { Suspense } from 'react'

import { CopyButton } from '../../interface/actions/CopyButton'
import { IconButton } from '../../interface/actions/IconButton'
import { saveFile } from '../../interface/saveFile'
import { STRINGS } from '../../strings'
import { PanelPage } from '../frame/SidePanel'
import { loadAhead } from '../navigation/loadAhead'
import type { Artifact } from './artifacts'
import { LoadingArtifact } from './LoadingArtifact'

const ArtifactContent = loadAhead(async () => (await import('./ArtifactContent')).ArtifactContent)

export const ARTIFACT_PARTS = [ArtifactContent]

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
      <Suspense fallback={<LoadingArtifact />}>
        <ArtifactContent key={artifact.label} artifact={artifact} />
      </Suspense>
    </PanelPage>
  )
}
