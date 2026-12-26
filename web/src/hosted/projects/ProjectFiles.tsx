import { FileText, Plus, Trash2 } from 'lucide-react'
import { type FormEvent, useCallback, useEffect, useId, useMemo, useRef, useState } from 'react'

import { SettingBox } from '../../features/settings/SettingBox'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { TextArea } from '../../interface/fields/TextArea'
import { TextField } from '../../interface/fields/TextField'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { Dialog } from '../../interface/overlays/Dialog'
import { useToast } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import {
  addProjectFile,
  deleteProjectFile,
  failureWithReason,
  listProjectFiles,
} from '../catalog/api'
import type { ProjectFileEntry } from '../types'

const TEXT = STRINGS.projects
const MEGABYTE = 1024 * 1024
const SHORT_TEXT = MEGABYTE / 4

const bytesOf = (text: string): number =>
  text.length < SHORT_TEXT ? text.length : new TextEncoder().encode(text).byteLength

const tooLarge = (bytes: number): string | undefined =>
  bytes > MEGABYTE
    ? TEXT.fileTooLarge((Math.ceil((bytes / MEGABYTE) * 10) / 10).toFixed(1))
    : undefined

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
  const [refusedBytes, setRefusedBytes] = useState<number | null>(null)
  const [working, setWorking] = useState(false)
  const problem = useMemo(() => tooLarge(refusedBytes ?? bytesOf(content)), [content, refusedBytes])
  const complete = name.trim() !== '' && content.trim() !== '' && problem === undefined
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
    const fits = tooLarge(file.size) === undefined
    setRefusedBytes(fits ? null : file.size)
    setContent(fits ? await file.text() : '')
  }
  return (
    <Dialog
      open
      onClose={onClose}
      width="medium"
      title={TEXT.addFile}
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
            {TEXT.addFile}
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
          {TEXT.chooseFile}
        </Button>
        <TextField
          label={TEXT.name}
          value={name}
          placeholder={TEXT.fileNamePlaceholder}
          onChange={(event) => setName(event.currentTarget.value)}
        />
        <TextArea
          label={TEXT.fileText}
          value={content}
          rows={8}
          error={problem}
          onChange={(event) => {
            setRefusedBytes(null)
            setContent(event.currentTarget.value)
          }}
        />
      </form>
    </Dialog>
  )
}

export function ProjectFiles({
  projectId,
  onOpen,
}: {
  projectId: string
  onOpen: (file: ProjectFileEntry) => void
}) {
  const toast = useToast()
  const tell = useProblem(toast)
  const tellNotLoaded = useProblem(toast)
  const [files, setFiles] = useState<ProjectFileEntry[]>([])
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState<ProjectFileEntry | null>(null)

  const load = useCallback(async () => {
    try {
      setFiles(await listProjectFiles(projectId))
      tellNotLoaded(null)
    } catch {
      tellNotLoaded(STRINGS.errors.project.loadReferenceFiles)
    }
  }, [projectId, tellNotLoaded])
  useEffect(() => {
    void load()
    return () => tellNotLoaded(null)
  }, [load, tellNotLoaded])

  const change = async (action: () => Promise<unknown>, failure: string) => {
    tell(null)
    try {
      await action()
      await load()
      return true
    } catch (error) {
      tell(failureWithReason(failure, error))
      return false
    }
  }
  return (
    <SettingBox
      title={TEXT.files}
      trailing={
        <IconButton icon={Plus} size="small" label={TEXT.addFile} onClick={() => setAdding(true)} />
      }
    >
      {files.length > 0 && (
        <ul className="-mx-2">
          {files.map((file) => (
            <li key={file.id}>
              <ListRow
                title={file.name}
                leading={<Icon icon={FileText} className="text-text-tertiary" />}
                className="min-h-9 px-2 touch:min-h-11"
                onSelect={() => onOpen(file)}
                actions={
                  <IconButton
                    icon={Trash2}
                    size="small"
                    label={TEXT.removeFile(file.name)}
                    className="not-touch:opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                    onClick={() => setRemoving(file)}
                  />
                }
              />
            </li>
          ))}
        </ul>
      )}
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
      {removing !== null && (
        <ConfirmDialog
          open
          danger
          title={TEXT.removeTitle(removing.name)}
          confirm={TEXT.removeFileButton}
          onClose={() => setRemoving(null)}
          onConfirm={() => {
            setRemoving(null)
            void change(
              () => deleteProjectFile(projectId, removing.id),
              STRINGS.errors.project.deleteReferenceFile,
            )
          }}
        />
      )}
    </SettingBox>
  )
}
