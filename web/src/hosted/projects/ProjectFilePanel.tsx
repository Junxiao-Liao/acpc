import { useEffect, useMemo, useState } from 'react'

import { ArtifactPane } from '../../features/artifacts/ArtifactPane'
import { fileArtifact } from '../../features/artifacts/artifacts'
import { LoadingArtifact } from '../../features/artifacts/LoadingArtifact'
import { PanelPage, SidePanel } from '../../features/frame/SidePanel'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { failureWithReason, fetchProjectFile } from '../catalog/api'
import type { ProjectFileEntry } from '../types'

export function ProjectFilePanel({
  file,
  onClose,
}: {
  file: ProjectFileEntry
  onClose: () => void
}) {
  const toast = useToast()
  const [content, setContent] = useState<string | null>(null)
  const artifact = useMemo(
    () => (content === null ? null : fileArtifact(file.name, content)),
    [file.name, content],
  )
  useEffect(() => {
    const controller = new AbortController()
    fetchProjectFile(file.project_id, file.id, controller.signal).then(
      (loaded) => setContent(loaded.content),
      (error: unknown) => {
        if (controller.signal.aborted) return
        toast(failureWithReason(STRINGS.errors.project.openReferenceFile, error), 'error')
        onClose()
      },
    )
    return () => controller.abort()
  }, [file, onClose, toast])
  return (
    <SidePanel label={file.name} onClose={onClose}>
      {artifact === null ? (
        <PanelPage title={file.name} onClose={onClose}>
          <LoadingArtifact />
        </PanelPage>
      ) : (
        <ArtifactPane artifact={artifact} onClose={onClose} />
      )}
    </SidePanel>
  )
}
