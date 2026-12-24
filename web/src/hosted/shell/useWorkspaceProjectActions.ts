import type { Dispatch, FormEvent, RefObject, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import { createProject } from '../catalog/api'
import type { Identity } from '../types'
import { workspaceActionFailure } from './workspaceActionFailure'

type WorkspaceProjectActionsOptions = {
  lifetime: RefObject<AbortController | null>
  setIdentity: (identity: Identity | null) => void
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
  reload: () => Promise<void>
  beginPending: () => boolean
  endPending: () => void
  projectHarness: string
  projectModel: string
  setPanel: Dispatch<SetStateAction<'project' | null>>
  setProjectHarness: Dispatch<SetStateAction<string>>
  setProjectModel: Dispatch<SetStateAction<string>>
}

export function useWorkspaceProjectActions({
  lifetime,
  setIdentity,
  setCatalogNotice,
  reload,
  beginPending,
  endPending,
  projectHarness,
  projectModel,
  setPanel,
  setProjectHarness,
  setProjectModel,
}: WorkspaceProjectActionsOptions) {
  const submitProject = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    const form = new FormData(event.currentTarget)
    const title = String(form.get('title') ?? '').trim()
    const instructions = String(form.get('instructions') ?? '')
    try {
      if (title === '') return
      await createProject(
        title,
        instructions,
        {
          default_harness: projectHarness || undefined,
          default_model: projectModel || undefined,
        },
        signal,
      )
      if (signal.aborted) return
      setPanel(null)
      setProjectHarness('')
      setProjectModel('')
      await reload()
    } catch (error) {
      workspaceActionFailure(
        error,
        STRINGS.errors.hosted.createProject,
        signal,
        setIdentity,
        setCatalogNotice,
      )
    } finally {
      endPending()
    }
  }

  return { submitProject }
}
