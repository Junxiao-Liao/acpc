import { useCallback, useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import { addProjectFile, deleteProjectFile, listProjectFiles, updateProject } from './api'
import type { Project, ProjectFile } from './types'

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

  const loadFiles = useCallback(async () => {
    try {
      setFiles(await listProjectFiles(project.id))
    } catch {
      setNotice('Could not load project reference files.')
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
      setNotice('Project defaults saved.')
      await onUpdated()
    } catch {
      setNotice('Could not update project defaults.')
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
      setNotice('Reference note added.')
      await loadFiles()
    } catch {
      setNotice('Could not add reference file.')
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
      setNotice('Could not delete reference file.')
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="create-panel" aria-label={`Project settings for ${project.title}`}>
      <div className="panel-header-row">
        <strong>Project: {project.title}</strong>
        <button type="button" className="quiet-button" onClick={onClose}>
          Close
        </button>
      </div>
      {notice !== '' && <p role="status" className="catalog-notice">{notice}</p>}
      <form className="create-form" onSubmit={(event) => void saveDefaults(event)}>
        <label htmlFor="edit-project-instructions">Instructions</label>
        <textarea
          id="edit-project-instructions"
          rows={3}
          maxLength={3000}
          value={instructions}
          onChange={(event) => setInstructions(event.currentTarget.value)}
        />
        <label htmlFor="edit-project-harness">Default harness</label>
        <input
          id="edit-project-harness"
          type="text"
          maxLength={120}
          value={defaultHarness}
          placeholder="e.g. lh or codex"
          onChange={(event) => setDefaultHarness(event.currentTarget.value)}
        />
        <label htmlFor="edit-project-model">Default model</label>
        <input
          id="edit-project-model"
          type="text"
          maxLength={120}
          value={defaultModel}
          placeholder="Optional model ID"
          onChange={(event) => setDefaultModel(event.currentTarget.value)}
        />
        <button type="submit" disabled={busy}>Save project settings</button>
      </form>
      <div className="project-files-section">
        <h4>Reference files &amp; notes</h4>
        {files.length > 0 && (
          <ul className="nav-list">
            {files.map((file) => (
              <li key={file.id} className="project-file-row">
                <span>{file.name}</span>
                <button type="button" className="quiet-button" disabled={busy} onClick={() => void removeFile(file.id)}>
                  Remove
                </button>
              </li>
            ))}
          </ul>
        )}
        <form className="create-form" onSubmit={(event) => void addFile(event)}>
          <label htmlFor="project-file-name">File name</label>
          <input
            id="project-file-name"
            type="text"
            maxLength={120}
            value={fileName}
            placeholder="architecture.md"
            onChange={(event) => setFileName(event.currentTarget.value)}
          />
          <label htmlFor="project-file-content">Content</label>
          <textarea
            id="project-file-content"
            rows={3}
            maxLength={32000}
            value={fileContent}
            onChange={(event) => setFileContent(event.currentTarget.value)}
          />
          <button type="submit" disabled={busy || fileName.trim() === '' || fileContent.trim() === ''}>
            Add reference note
          </button>
        </form>
      </div>
    </section>
  )
}
