import type { FormEvent } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useSheetDismiss } from '../../features/useSheetDismiss'
import { STRINGS } from '../../strings'
import { TargetCatalogFields } from '../controls/TargetCatalogFields'
import type { Project, ProjectFile } from '../types'
import { addProjectFile, deleteProjectFile, listProjectFiles, updateProject } from './api'

type Props = {
  project: Project
  onUpdated: () => Promise<void>
  onClose: () => void
}

export function ProjectInspector({ project, onUpdated, onClose }: Props) {
  const [instructions, setInstructions] = useState(project.instructions)
  const [defaultHarness, setDefaultHarness] = useState(project.default_harness ?? '')
  const [defaultModel, setDefaultModel] = useState(project.default_model ?? '')
  const [files, setFiles] = useState<ProjectFile[]>([])
  const [fileName, setFileName] = useState('')
  const [fileContent, setFileContent] = useState('')
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const closeRef = useRef<HTMLButtonElement>(null)
  useSheetDismiss(onClose, closeRef)

  const loadFiles = useCallback(async () => {
    try {
      setFiles(await listProjectFiles(project.id))
    } catch {
      setNotice(STRINGS.errors.project.loadReferenceFiles)
    }
  }, [project.id])

  useEffect(() => {
    setInstructions(project.instructions)
    setDefaultHarness(project.default_harness ?? '')
    setDefaultModel(project.default_model ?? '')
    void loadFiles()
  }, [project, loadFiles])

  const saveDefaults = async (event: FormEvent) => {
    event.preventDefault()
    if (busy) return
    setBusy(true)
    try {
      await updateProject(project.id, {
        instructions,
        default_harness: defaultHarness.trim(),
        default_model: defaultModel.trim(),
      })
      setNotice(STRINGS.settings.project.defaultsSaved)
      await onUpdated()
    } catch {
      setNotice(STRINGS.errors.project.updateDefaults)
    } finally {
      setBusy(false)
    }
  }

  const addFile = async (event: FormEvent) => {
    event.preventDefault()
    if (busy || fileName.trim() === '' || fileContent.trim() === '') return
    setBusy(true)
    try {
      await addProjectFile(project.id, fileName.trim(), fileContent)
      setFileName('')
      setFileContent('')
      setNotice(STRINGS.settings.project.referenceNoteAdded)
      await loadFiles()
    } catch {
      setNotice(STRINGS.errors.project.addReferenceFile)
    } finally {
      setBusy(false)
    }
  }

  const removeFile = async (fileId: string) => {
    if (busy) return
    setBusy(true)
    try {
      await deleteProjectFile(project.id, fileId)
      await loadFiles()
    } catch {
      setNotice(STRINGS.errors.project.deleteReferenceFile)
    } finally {
      setBusy(false)
    }
  }

  return (
    <section
      className="create-panel project-inspector"
      aria-label={STRINGS.settings.project.ariaLabel(project.title)}
    >
      <div className="panel-header-row">
        <strong>{STRINGS.settings.project.projectTitle(project.title)}</strong>
        <button ref={closeRef} type="button" className="quiet-button" onClick={onClose}>
          {STRINGS.common.actions.close}
        </button>
      </div>
      {notice !== '' && (
        <p role="status" className="catalog-notice">
          {notice}
        </p>
      )}
      <form className="create-form" onSubmit={(event) => void saveDefaults(event)}>
        <label htmlFor="edit-project-instructions">{STRINGS.settings.project.instructions}</label>
        <textarea
          id="edit-project-instructions"
          rows={3}
          maxLength={3000}
          value={instructions}
          onChange={(event) => setInstructions(event.currentTarget.value)}
        />
        <TargetCatalogFields
          idPrefix="edit-project"
          harness={defaultHarness}
          model={defaultModel}
          disabled={busy}
          onChange={(nextHarness, nextModel) => {
            setDefaultHarness(nextHarness)
            setDefaultModel(nextModel)
          }}
        />
        <button type="submit" disabled={busy}>
          {STRINGS.settings.project.saveSettings}
        </button>
      </form>
      <div className="project-files-section">
        <h4>{STRINGS.settings.project.referenceFilesAndNotes}</h4>
        {files.length > 0 && (
          <ul className="nav-list">
            {files.map((file) => (
              <li key={file.id} className="project-file-row">
                <span>{file.name}</span>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => void removeFile(file.id)}
                >
                  {STRINGS.common.actions.remove}
                </button>
              </li>
            ))}
          </ul>
        )}
        <form className="create-form" onSubmit={(event) => void addFile(event)}>
          <label htmlFor="project-file-name">{STRINGS.settings.project.fileName}</label>
          <input
            id="project-file-name"
            type="text"
            maxLength={120}
            value={fileName}
            placeholder={STRINGS.settings.project.fileNamePlaceholder}
            onChange={(event) => setFileName(event.currentTarget.value)}
          />
          <label htmlFor="project-file-content">{STRINGS.settings.project.content}</label>
          <textarea
            id="project-file-content"
            rows={3}
            maxLength={32000}
            value={fileContent}
            onChange={(event) => setFileContent(event.currentTarget.value)}
          />
          <button
            type="submit"
            disabled={busy || fileName.trim() === '' || fileContent.trim() === ''}
          >
            {STRINGS.settings.project.addReferenceNote}
          </button>
        </form>
      </div>
    </section>
  )
}
