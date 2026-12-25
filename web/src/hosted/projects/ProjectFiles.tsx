import { FileText, Plus, X } from 'lucide-react'
import { type FormEvent, useCallback, useEffect, useId, useRef, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { TextArea } from '../../interface/fields/TextArea'
import { TextField } from '../../interface/fields/TextField'
import { Icon } from '../../interface/Icon'
import { Dialog } from '../../interface/overlays/Dialog'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { addProjectFile, deleteProjectFile, listProjectFiles } from '../catalog/api'
import type { ProjectFile } from '../types'

const MOST_CHARACTERS = 32_000

function AddFileDialog({
  onAdd,
  onClose,
}: {
  onAdd: (name: string, content: string) => Promise<boolean>
  onClose: () => void
}) {
  const formId = useId()
  const picker = useRef<HTMLInputElement>(null)
  const [name, setName] = useState('')
  const [content, setContent] = useState('')
  const [working, setWorking] = useState(false)
  const complete = name.trim() !== '' && content.trim() !== ''
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (!complete || working) return
    setWorking(true)
    if (await onAdd(name.trim(), content)) onClose()
    else setWorking(false)
  }
  const take = async (file: File | undefined) => {
    if (file === undefined) return
    setName(file.name)
    setContent((await file.text()).slice(0, MOST_CHARACTERS))
  }
  return (
    <Dialog
      open
      onClose={onClose}
      width="medium"
      title={STRINGS.projects.addFile}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            working={working}
            disabled={!complete}
          >
            {STRINGS.projects.addFile}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <input
          ref={picker}
          type="file"
          hidden
          onChange={(event) => void take(event.currentTarget.files?.[0])}
        />
        <Button className="self-start" onClick={() => picker.current?.click()}>
          {STRINGS.projects.chooseFile}
        </Button>
        <TextField
          label={STRINGS.projects.name}
          value={name}
          maxLength={120}
          placeholder={STRINGS.projects.fileNamePlaceholder}
          onChange={(event) => setName(event.currentTarget.value)}
        />
        <TextArea
          label={STRINGS.projects.fileText}
          value={content}
          rows={8}
          maxLength={MOST_CHARACTERS}
          onChange={(event) => setContent(event.currentTarget.value)}
        />
      </form>
    </Dialog>
  )
}

export function ProjectFiles({ projectId }: { projectId: string }) {
  const toast = useToast()
  const [files, setFiles] = useState<ProjectFile[]>([])
  const [adding, setAdding] = useState(false)

  const load = useCallback(async () => {
    try {
      setFiles(await listProjectFiles(projectId))
    } catch {
      toast(STRINGS.errors.project.loadReferenceFiles, 'error')
    }
  }, [projectId, toast])
  useEffect(() => {
    void load()
  }, [load])

  const change = async (action: () => Promise<unknown>, failure: string) => {
    try {
      await action()
      await load()
      return true
    } catch {
      toast(failure, 'error')
      return false
    }
  }
  return (
    <section aria-label={STRINGS.projects.files}>
      <header className="flex items-center justify-between">
        <h2 className="font-medium">{STRINGS.projects.files}</h2>
        <IconButton
          icon={Plus}
          size="small"
          label={STRINGS.projects.addFile}
          onClick={() => setAdding(true)}
        />
      </header>
      <ul className="mt-1 flex flex-col">
        {files.map((file) => (
          <li key={file.id} className="group flex min-h-9 items-center gap-2 touch:min-h-11">
            <Icon icon={FileText} className="text-text-tertiary" />
            <span className="min-w-0 flex-1 truncate">{file.name}</span>
            <IconButton
              icon={X}
              size="small"
              label={STRINGS.projects.removeFile(file.name)}
              className="not-touch:opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
              onClick={() =>
                void change(
                  () => deleteProjectFile(projectId, file.id),
                  STRINGS.errors.project.deleteReferenceFile,
                )
              }
            />
          </li>
        ))}
      </ul>
      {adding && (
        <AddFileDialog
          onClose={() => setAdding(false)}
          onAdd={(name, content) =>
            change(
              () => addProjectFile(projectId, name, content),
              STRINGS.errors.project.addReferenceFile,
            )
          }
        />
      )}
    </section>
  )
}
