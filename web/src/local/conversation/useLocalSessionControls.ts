import { useCallback, useEffect, useState } from 'react'

import { controlsWithMode, controlsWithThoughtLevel } from '../../hosted/controls/modelEffort'
import type { ModelSearchResult, SessionControls } from '../../hosted/types'
import { STRINGS } from '../../strings'
import { replyError } from '../api'

export function useLocalSessionControls(
  id: string,
  active: boolean,
  setNotice: (notice: string) => void,
) {
  const [controls, setControls] = useState<SessionControls | undefined>(undefined)
  const [selectedMode, setSelectedMode] = useState<string | undefined>(undefined)
  const [busy, setBusy] = useState(false)

  const refreshControls = useCallback(async () => {
    const api = window.acpcLocal
    if (api === undefined || !active) {
      setControls(undefined)
      return
    }
    try {
      const [reply, settingsReply] = await Promise.all([
        api.controls(id),
        api.settings().catch(() => null),
      ])
      if (reply.status === 200 && reply.data !== null) setControls(reply.data)
      const savedMode =
        settingsReply?.status === 200 ? settingsReply.data?.approval_mode : undefined
      if (typeof savedMode === 'string' && savedMode.trim() !== '')
        setSelectedMode(savedMode.trim())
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
        return {
          guidance: STRINGS.works.controls.resumeToSearchModels,
          matches: [],
          total_available: 0,
        }
      }
      const reply = await api.searchModels(id, query)
      if (reply.status === 200 && reply.data !== null) return reply.data
      return {
        guidance: replyError(reply, STRINGS.errors.modelCatalogUnavailable),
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
          else
            setControls((current) =>
              current === undefined ? current : { ...current, current_model: modelId },
            )
          setNotice(STRINGS.works.controls.modelChanged(modelId))
          return true
        } else {
          setNotice(replyError(reply, STRINGS.errors.local.changeModel))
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
          else
            setControls((current) =>
              current === undefined ? current : controlsWithThoughtLevel(current, thoughtLevel),
            )
          setNotice(STRINGS.works.controls.effortChanged(thoughtLevel))
        } else {
          setNotice(replyError(reply, STRINGS.errors.local.changeEffort))
        }
      } finally {
        setBusy(false)
      }
    },
    [active, busy, id, setNotice],
  )

  const selectMode = useCallback(
    async (modeId: string) => {
      const api = window.acpcLocal
      if (api?.setMode === undefined || !active || busy) return
      setBusy(true)
      try {
        const reply = await api.setMode(id, modeId)
        if (reply.status === 200) {
          const resolved = reply.data?.mode_id ?? modeId
          setSelectedMode(resolved)
          const refreshed = await api.controls(id)
          if (refreshed.status === 200 && refreshed.data !== null) setControls(refreshed.data)
          else
            setControls((current) =>
              current === undefined ? current : controlsWithMode(current, resolved),
            )
          setNotice(STRINGS.works.controls.modeChanged(resolved))
        } else {
          setNotice(replyError(reply, STRINGS.errors.local.changeMode))
        }
      } finally {
        setBusy(false)
      }
    },
    [active, busy, id, setNotice],
  )

  return {
    controls,
    selectedMode,
    busy,
    refreshControls,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
  }
}
