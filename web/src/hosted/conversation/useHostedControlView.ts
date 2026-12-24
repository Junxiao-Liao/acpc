import { useCallback, useEffect, useMemo, useState } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import { fetchWorkFiles } from '../catalog/api'
import { liveControlValues, modeControl, thoughtLevelControl } from '../controls/modelEffort'
import type { Conversation as Selection, SessionControls, SessionEvent } from '../types'
import type { ComposerBuiltinCommand } from '../../features/conversation/composer/Composer'
import { projectSlashState } from '../../features/conversation/slashCommands'

type HostedControlViewOptions = {
  selection: Selection
  closed: boolean
  liveEvents: SessionEvent[]
  secretControls: SessionControls | null
  setModelControlSignal: Dispatch<SetStateAction<number>>
}

export function useHostedControlView({
  selection,
  closed,
  liveEvents,
  secretControls,
  setModelControlSignal,
}: HostedControlViewOptions) {
  const effectiveControls = selection.kind === 'secret' ? (secretControls ?? undefined) : selection.controls
  const thoughtControl = thoughtLevelControl(effectiveControls)
  const liveControls = useMemo(() => liveControlValues(liveEvents, selection.id), [liveEvents, selection.id])
  const [optimisticEffort, setOptimisticEffort] = useState<string | undefined>(undefined)
  const [optimisticModel, setOptimisticModel] = useState<string | undefined>(undefined)
  useEffect(() => {
    setOptimisticEffort(undefined)
  }, [selection.id, liveControls.effort, thoughtControl.current])
  useEffect(() => {
    setOptimisticModel(undefined)
  }, [selection.id, liveControls.model, effectiveControls?.current_model])
  const controlEffortOptions = liveControls.effortOptions ?? thoughtControl.options
  const slashState = useMemo(
    () => projectSlashState(liveEvents, effectiveControls?.commands, selection.harness, selection.id),
    [effectiveControls?.commands, selection.harness, selection.id, liveEvents],
  )
  const canControlSession = (selection.kind === 'work' || selection.kind === 'secret') && ((effectiveControls?.models.length ?? 0) > 0 || controlEffortOptions.length > 0)
  const modeControlOptions = modeControl(effectiveControls)
  const controlModeOptions = liveControls.modeOptions ?? modeControlOptions.options
  const supportsMode = (selection.kind === 'work'
    && (selection.origin === 'hosted' || (selection.bridge_capabilities ?? []).includes('set_mode')))
    || selection.kind === 'secret'
  const [optimisticMode, setOptimisticMode] = useState<string | undefined>(undefined)
  useEffect(() => {
    setOptimisticMode(undefined)
  }, [selection.id, liveControls.mode, modeControlOptions.current])
  const currentMode = optimisticMode ?? liveControls.mode ?? modeControlOptions.current ?? controlModeOptions[0]?.value
  const openModelControl = useCallback(() => {
    setModelControlSignal((current) => current + 1)
  }, [setModelControlSignal])
  const builtinCommands = useMemo<readonly ComposerBuiltinCommand[]>(
    () => canControlSession && !closed ? ['tiers'] : [],
    [canControlSession, closed],
  )
  const handleBuiltinCommand = useCallback((command: ComposerBuiltinCommand) => {
    if (command === 'tiers') openModelControl()
  }, [openModelControl])
  const canSearchFiles = selection.kind === 'work'
    && selection.origin === 'local'
    && (selection.bridge_capabilities ?? []).includes('file_search')
  const searchSessionFiles = useCallback(
    async (query: string) => {
      if (!canSearchFiles) return []
      try {
        const result = await fetchWorkFiles(selection.id, query)
        return Array.isArray(result.files) ? result.files : []
      } catch {
        return []
      }
    },
    [canSearchFiles, selection.id],
  )

  return {
    effectiveControls,
    thoughtControl,
    liveControls,
    optimisticEffort,
    setOptimisticEffort,
    optimisticModel,
    setOptimisticModel,
    controlEffortOptions,
    slashState,
    canControlSession,
    controlModeOptions,
    supportsMode,
    optimisticMode,
    setOptimisticMode,
    currentMode,
    builtinCommands,
    handleBuiltinCommand,
    canSearchFiles,
    searchSessionFiles,
  }
}
