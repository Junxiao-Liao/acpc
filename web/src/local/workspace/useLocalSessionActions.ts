import type { Dispatch, SetStateAction } from 'react'
import { useCallback } from 'react'
import { STRINGS } from '../../strings'
import type { LocalApi } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import type { ActivePanel } from './useLocalWorkspaceData'

type LocalSessionActionsOptions = {
  api: LocalApi | undefined
  harness: string
  busy: boolean
  mutate: (label: string, action: () => Promise<void>) => Promise<void> | void
  refresh: () => Promise<void>
  setNotice: Dispatch<SetStateAction<string>>
  setBusyLabel: Dispatch<SetStateAction<string | null>>
  setActiveIds: Dispatch<SetStateAction<ReadonlySet<string>>>
  setSelectedId: Dispatch<SetStateAction<string | null>>
  setNavCollapsed: Dispatch<SetStateAction<boolean>>
  setPanel: Dispatch<SetStateAction<ActivePanel>>
}

export function useLocalSessionActions({
  api,
  harness,
  busy,
  mutate,
  refresh,
  setNotice,
  setBusyLabel,
  setActiveIds,
  setSelectedId,
  setNavCollapsed,
  setPanel,
}: LocalSessionActionsOptions) {
  const create = () =>
    mutate(STRINGS.works.localWorkspace.startingSession(harness), async () => {
      if (api === undefined || harness === '') return
      try {
        const created = requireData(requireSuccess(await api.create(harness)))
        setActiveIds((current) => new Set(current).add(created.id))
        setSelectedId(created.id)
        setNavCollapsed(true)
        setPanel('none')
        await refresh()
      } catch (error) {
        setNotice(errorMessage(error, STRINGS.errors.local.startSession))
      }
    })

  const resume = async (id: string): Promise<boolean> => {
    if (api === undefined || busy) return false
    setBusyLabel(STRINGS.works.localWorkspace.resumingSession(id.slice(0, 8)))
    try {
      requireSuccess(await api.resume(id))
      setActiveIds((current) => new Set(current).add(id))
      setNotice('')
      return true
    } catch (error) {
      setNotice(errorMessage(error, STRINGS.errors.local.resumeSession))
      return false
    } finally {
      setBusyLabel(null)
    }
  }

  const release = (id: string) =>
    mutate(STRINGS.works.localWorkspace.stoppingSession(id.slice(0, 8)), async () => {
      if (api === undefined) return
      try {
        requireSuccess(await api.release(id))
        setActiveIds((current) => {
          const next = new Set(current)
          next.delete(id)
          return next
        })
        setNotice('')
      } catch (error) {
        setNotice(errorMessage(error, STRINGS.errors.local.stopSession))
      }
    })

  const markSessionActive = useCallback(
    (id: string) => {
      setActiveIds((current) => new Set(current).add(id))
      setSelectedId(id)
      setNavCollapsed(true)
    },
    [setActiveIds, setNavCollapsed, setSelectedId],
  )

  return { create, resume, release, markSessionActive }
}
