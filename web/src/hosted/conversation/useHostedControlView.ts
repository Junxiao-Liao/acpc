import type { Dispatch, SetStateAction } from 'react'
import { useCallback, useMemo, useState } from 'react'
import type { ComposerBuiltinCommand } from '../../features/conversation/composer/composerTypes'
import { projectSlashState } from '../../features/conversation/slashCommands'
import { fetchWorkFiles } from '../catalog/api'
import { liveControlValues, modeControl, thoughtLevelControl } from '../controls/modelEffort'
import type { Conversation as Selection, SessionControls, SessionEvent } from '../types'
import { runsOnServer, skillsAmong } from './serverChatCommands'

type HostedControlViewOptions = {
  selection: Selection
  closed: boolean
  liveEvents: readonly SessionEvent[]
  secretControls: SessionControls | null
  setModelControlSignal: Dispatch<SetStateAction<number>>
}

function useKeyedOptimisticValue(key: string) {
  const [state, setState] = useState<{ key: string; value: string } | undefined>(undefined)
  const value = state?.key === key ? state.value : undefined
  const setValue = useCallback(
    (next: string | undefined) => {
      setState(next === undefined ? undefined : { key, value: next })
    },
    [key],
  )
  return [value, setValue] as const
}

function supportsModeSelection(selection: Selection): boolean {
  if (selection.kind === 'secret') return true
  if (selection.kind !== 'work') return false
  return selection.origin === 'hosted' || (selection.bridge_capabilities ?? []).includes('set_mode')
}

function canControlSelection(
  selection: Selection,
  controls: SessionControls | undefined,
  effortCount: number,
): boolean {
  if (selection.kind !== 'work' && selection.kind !== 'secret') return false
  return (controls?.models.length ?? 0) > 0 || effortCount > 0
}

function canSearchSelectionFiles(selection: Selection): boolean {
  return (
    selection.kind === 'work' &&
    selection.origin === 'local' &&
    (selection.bridge_capabilities ?? []).includes('file_search')
  )
}

export function useHostedControlView({
  selection,
  closed,
  liveEvents,
  secretControls,
  setModelControlSignal,
}: HostedControlViewOptions) {
  const effectiveControls =
    selection.kind === 'secret' ? (secretControls ?? undefined) : selection.controls
  const thoughtControl = thoughtLevelControl(effectiveControls)
  const liveControls = useMemo(
    () => liveControlValues(liveEvents, selection.id),
    [liveEvents, selection.id],
  )
  const nextTurn = liveControls.nextTurn?.seq ?? ''
  const effortKey = `${selection.id}\0${nextTurn}\0${liveControls.effort ?? ''}\0${thoughtControl.current ?? ''}`
  const modelKey = `${selection.id}\0${nextTurn}\0${liveControls.model ?? ''}\0${effectiveControls?.current_model ?? ''}`
  const [optimisticEffort, setOptimisticEffort] = useKeyedOptimisticValue(effortKey)
  const [optimisticModel, setOptimisticModel] = useKeyedOptimisticValue(modelKey)
  const modelId = optimisticModel ?? liveControls.model ?? effectiveControls?.current_model
  const currentModel =
    modelId === undefined
      ? undefined
      : (effectiveControls?.models.find(({ id }) => id === modelId) ?? {
          id: modelId,
          name: undefined,
        })
  const controlEffortOptions = liveControls.effortOptions ?? thoughtControl.options
  const onServer = runsOnServer(selection)
  const slashState = useMemo(() => {
    const known = projectSlashState(
      liveEvents,
      effectiveControls?.commands,
      selection.harness,
      selection.id,
    )
    return onServer ? { ...known, commands: skillsAmong(known.commands) } : known
  }, [effectiveControls?.commands, selection.harness, selection.id, liveEvents, onServer])
  const canControlSession = canControlSelection(
    selection,
    effectiveControls,
    controlEffortOptions.length,
  )
  const modeControlOptions = modeControl(effectiveControls)
  const controlModeOptions = liveControls.modeOptions ?? modeControlOptions.options
  const supportsMode = supportsModeSelection(selection)
  const modeKey = `${selection.id}\0${liveControls.mode ?? ''}\0${modeControlOptions.current ?? ''}`
  const [optimisticMode, setOptimisticMode] = useKeyedOptimisticValue(modeKey)
  const currentMode =
    optimisticMode ??
    liveControls.mode ??
    modeControlOptions.current ??
    controlModeOptions[0]?.value
  const openModelControl = useCallback(() => {
    setModelControlSignal((current) => current + 1)
  }, [setModelControlSignal])
  const builtinCommands = useMemo<readonly ComposerBuiltinCommand[]>(
    () => (canControlSession && !closed && !onServer ? ['tiers'] : []),
    [canControlSession, closed, onServer],
  )
  const handleBuiltinCommand = useCallback(
    (command: ComposerBuiltinCommand) => {
      if (command === 'tiers') openModelControl()
    },
    [openModelControl],
  )
  const canSearchFiles = canSearchSelectionFiles(selection)
  const searchSessionFiles = useCallback(
    async (query: string) => {
      if (!canSearchFiles) return { files: [] }
      const found = await fetchWorkFiles(selection.id, query)
      return Array.isArray(found.files) ? found : { files: [] }
    },
    [canSearchFiles, selection.id],
  )

  return {
    effectiveControls,
    thoughtControl,
    liveControls,
    optimisticEffort,
    setOptimisticEffort,
    currentModel,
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
    openModelControl,
    canSearchFiles,
    searchSessionFiles,
  }
}
