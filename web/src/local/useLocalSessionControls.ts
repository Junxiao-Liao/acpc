import { useCallback, useEffect, useState } from 'react'

import { controlsWithThoughtLevel } from '../hosted/modelEffort'
import type { ModelSearchResult, SessionControls } from '../hosted/types'
import { replyError } from './api'

export function useLocalSessionControls(
  id: string,
  active: boolean,
  setNotice: (notice: string) => void,
) {
  const [controls, setControls] = useState<SessionControls | undefined>(undefined)
  const [busy, setBusy] = useState(false)

  const refreshControls = useCallback(async () => {
    const api = window.acpcLocal
    if (api === undefined || !active) {
      setControls(undefined)
      return
    }
    try {
      const reply = await api.controls(id)
      if (reply.status === 200 && reply.data !== null) setControls(reply.data)
    } catch {
      setControls(undefined)
    }
  }, [active, id])

  useEffect(() => {
    void refreshControls()
  }, [refreshControls])

  const searchModels = useCallback(
    async (query: string): Promise<ModelSearchResult> => {
      const api = window.acpcLocal
      if (api === undefined || !active) {
        return { guidance: 'Resume the session to search models.', matches: [], total_available: 0 }
      }
      const reply = await api.searchModels(id, query)
      if (reply.status === 200 && reply.data !== null) return reply.data
      return {
        guidance: replyError(reply, 'Model catalog unavailable.'),
        matches: [],
        total_available: 0,
      }
    },
    [active, id],
  )

  const selectModel = useCallback(
    async (modelId: string) => {
      const api = window.acpcLocal
      if (api === undefined || !active || busy) return false
      setBusy(true)
      try {
        const reply = await api.setModel(id, modelId)
        if (reply.status === 200) {
          const refreshed = await api.controls(id)
          if (refreshed.status === 200 && refreshed.data !== null) setControls(refreshed.data)
          else setControls((current) => current === undefined ? current : { ...current, current_model: modelId })
          setNotice(`Model changed to ${modelId}.`)
          return true
        } else {
          setNotice(replyError(reply, 'Could not change model.'))
        }
      } finally {
        setBusy(false)
      }
      return false
    },
    [active, busy, id, setNotice],
  )

  const selectEffort = useCallback(
    async (thoughtLevel: string) => {
      const api = window.acpcLocal
      if (api === undefined || !active || busy) return
      setBusy(true)
      try {
        const reply = await api.setEffort(id, thoughtLevel)
        if (reply.status === 200) {
          const refreshed = await api.controls(id)
          if (refreshed.status === 200 && refreshed.data !== null) setControls(refreshed.data)
          else setControls((current) => current === undefined ? current : controlsWithThoughtLevel(current, thoughtLevel))
          setNotice(`Effort changed to ${thoughtLevel}.`)
        } else {
          setNotice(replyError(reply, 'Could not change effort.'))
        }
      } finally {
        setBusy(false)
      }
    },
    [active, busy, id, setNotice],
  )

  return { controls, busy, refreshControls, searchModels, selectModel, selectEffort }
}
