import type { Dispatch, SetStateAction } from 'react'
import { useCallback, useEffect, useMemo } from 'react'

import type { ComposerBuiltinCommand } from '../../features/conversation/composer/composerTypes'
import { projectSlashState } from '../../features/conversation/slashCommands'
import {
  liveControlValues,
  modeControl,
  thoughtLevelControl,
} from '../../hosted/controls/modelEffort'
import type { SessionEvent } from '../api'
import type { useLocalSessionControls } from './useLocalSessionControls'

type LocalConversationControlViewOptions = {
  id: string
  active: boolean
  harnessSlug: string | undefined
  liveEvents: readonly SessionEvent[]
  controlsState: ReturnType<typeof useLocalSessionControls>
  setModelControlSignal: Dispatch<SetStateAction<number>>
  openBridge: () => void
  onResume: () => Promise<boolean>
}

export function useLocalConversationControlView({
  id,
  active,
  harnessSlug,
  liveEvents,
  controlsState,
  setModelControlSignal,
  openBridge,
  onResume,
}: LocalConversationControlViewOptions) {
  const thoughtControl = thoughtLevelControl(controlsState.controls)
  const activeModeControl = modeControl(controlsState.controls)
  const liveControls = useMemo(() => liveControlValues(liveEvents, id), [liveEvents, id])
  const { refreshControls } = controlsState
  const nextTurnChange = liveControls.nextTurn?.seq
  useEffect(() => {
    if (nextTurnChange !== undefined) void refreshControls()
  }, [nextTurnChange, refreshControls])
  const controlEffortOptions = liveControls.effortOptions ?? thoughtControl.options
  const controlModeOptions = liveControls.modeOptions ?? activeModeControl.options
  const slashState = useMemo(
    () => projectSlashState(liveEvents, controlsState.controls?.commands, harnessSlug, id),
    [controlsState.controls?.commands, harnessSlug, id, liveEvents],
  )
  const searchSessionFiles = useCallback(
    async (query: string) => {
      const searchFiles = window.acpcLocal?.searchFiles
      if (searchFiles === undefined || !active) return []
      try {
        const reply = await searchFiles(id, query)
        if (reply.status === 200 && reply.data !== null) return reply.data.files
      } catch {
        return []
      }
      return []
    },
    [active, id],
  )
  const currentMode =
    liveControls.mode ??
    activeModeControl.current ??
    controlsState.selectedMode ??
    controlModeOptions[0]?.value ??
    'manual'
  const openModelControl = useCallback(() => {
    setModelControlSignal((current) => current + 1)
  }, [setModelControlSignal])
  const builtinCommands = useMemo<readonly ComposerBuiltinCommand[]>(() => {
    if (!active) return ['connect']
    return ['tiers', 'bridge']
  }, [active])
  const handleBuiltinCommand = useCallback(
    (command: ComposerBuiltinCommand) => {
      if (command === 'connect') void onResume()
      else if (command === 'tiers') openModelControl()
      else if (command === 'bridge') openBridge()
    },
    [onResume, openModelControl, openBridge],
  )

  return {
    thoughtControl,
    liveControls,
    controlEffortOptions,
    controlModeOptions,
    slashState,
    searchSessionFiles,
    currentMode,
    builtinCommands,
    handleBuiltinCommand,
    openModelControl,
  }
}
