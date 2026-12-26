import { record } from '../../features/conversation/timeline/values'
import { APPROVAL_MODES } from '../../features/models/approvalModes'
import type { SessionConfigChoice, SessionControls, SessionEvent } from '../types'

type ThoughtLevelControl = {
  current?: string
  options: SessionConfigChoice[]
}

type ModeChoiceCarrier = SessionControls & { mode_choices?: SessionConfigChoice[] }

export function modeControl(controls: SessionControls | undefined): ThoughtLevelControl {
  const resolved = (controls as ModeChoiceCarrier | undefined)?.mode_choices
  if (Array.isArray(resolved) && resolved.length > 0) {
    const option = (controls?.config_options ?? []).find(
      (item) => item.category === 'mode' && item.kind.type === 'select',
    )
    const current =
      option !== undefined && option.kind.type === 'select' ? option.kind.current_value : undefined
    return { current, options: resolved }
  }
  const option = (controls?.config_options ?? []).find(
    (item) => item.category === 'mode' && item.kind.type === 'select',
  )
  if (option !== undefined && option.kind.type === 'select' && option.kind.options.length > 0) {
    return { current: option.kind.current_value, options: option.kind.options }
  }
  return {
    current: undefined,
    options: APPROVAL_MODES.filter((option) => option.value !== 'auto'),
  }
}

export function controlsWithMode(controls: SessionControls, modeId: string): SessionControls {
  return {
    ...controls,
    config_options: (controls.config_options ?? []).map((option) => {
      if (option.category !== 'mode' || option.kind.type !== 'select') return option
      return { ...option, kind: { ...option.kind, current_value: modeId } }
    }),
  }
}

export function thoughtLevelControl(controls: SessionControls | undefined): ThoughtLevelControl {
  const option = (controls?.config_options ?? []).find(
    (item) => item.category === 'thought_level' && item.kind.type === 'select',
  )
  if (option === undefined || option.kind.type !== 'select') return { options: [] }
  return { current: option.kind.current_value, options: option.kind.options }
}

export function controlsWithThoughtLevel(
  controls: SessionControls,
  thoughtLevel: string,
): SessionControls {
  return {
    ...controls,
    config_options: (controls.config_options ?? []).map((option) => {
      if (option.category !== 'thought_level' || option.kind.type !== 'select') return option
      return { ...option, kind: { ...option.kind, current_value: thoughtLevel } }
    }),
  }
}

function scopedRoot(event: SessionEvent, logicalId: string | undefined): boolean {
  return (
    typeof event.session_id !== 'string' ||
    event.session_id === '' ||
    event.session_id === logicalId
  )
}

function firstNonEmptyString(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === 'string' && value !== '')
}

function firstString(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === 'string')
}

function choiceFromItem(
  item: Record<string, unknown>,
  group: string | undefined,
  out: SessionConfigChoice[],
): SessionConfigChoice | null {
  const choiceValue = firstNonEmptyString(item.value, item.modelId, item.id)
  if (choiceValue === undefined || out.some((choice) => choice.value === choiceValue)) return null
  const name = firstNonEmptyString(item.name) ?? choiceValue
  const description = firstNonEmptyString(item.description)
  return {
    value: choiceValue,
    name,
    ...(description !== undefined ? { description } : {}),
    ...(group !== undefined ? { group } : {}),
  }
}

function collectConfigChoices(
  items: readonly unknown[],
  inheritedGroup?: string,
  out: SessionConfigChoice[] = [],
): SessionConfigChoice[] {
  for (const value of items) {
    const item = record(value)
    if (item === null) continue
    const nested = Array.isArray(item.options) ? item.options : undefined
    const group =
      firstNonEmptyString(item.groupId, item.group, nested !== undefined ? item.name : undefined) ??
      inheritedGroup
    if (nested !== undefined) {
      collectConfigChoices(nested, group, out)
      continue
    }
    const choice = choiceFromItem(item, group, out)
    if (choice !== null) out.push(choice)
  }
  return out
}

function categoryOption(
  value: unknown,
  category: string,
): { current?: string; options?: SessionConfigChoice[] } | undefined {
  const option = record(value)
  if (option?.category !== category) return undefined
  const kind = record(option.kind)
  const current = firstString(
    option.currentValue,
    option.current_value,
    kind?.current_value,
    kind?.currentValue,
  )
  const rawOptions = Array.isArray(option.options)
    ? option.options
    : Array.isArray(kind?.options)
      ? kind.options
      : []
  return { current, options: collectConfigChoices(rawOptions) }
}

function configOptions(update: Record<string, unknown>): unknown[] | undefined {
  if (Array.isArray(update.configOptions)) return update.configOptions
  if (Array.isArray(update.config_options)) return update.config_options
  return undefined
}

type LiveControlsAccumulator = {
  model?: string
  effort?: string
  effortOptions?: SessionConfigChoice[]
  effortSeen: boolean
  mode?: string
  modeOptions?: SessionConfigChoice[]
  modeSeen: boolean
  nextTurn?: NextTurnSettings
}

export type NextTurnSettings = {
  seq: number
  harness?: string
  model?: string
  effort?: string
}

function applyNextTurnUpdate(
  state: LiveControlsAccumulator,
  update: Record<string, unknown>,
  seq: number,
) {
  if (update.sessionUpdate !== 'next_turn_update' || state.nextTurn !== undefined) return
  state.nextTurn = {
    seq,
    harness: firstNonEmptyString(update.harnessId),
    model: firstNonEmptyString(update.modelId),
    effort: firstNonEmptyString(update.thoughtLevel),
  }
}

function applyModelUpdate(state: LiveControlsAccumulator, update: Record<string, unknown>) {
  if (update.sessionUpdate !== 'current_model_update' || state.model !== undefined) return
  state.model = firstString(
    update.currentModelId,
    update.modelId,
    update.current_model_id,
    record(update.models)?.currentModelId,
  )
}

function applyModeUpdate(state: LiveControlsAccumulator, update: Record<string, unknown>) {
  if (update.sessionUpdate !== 'current_mode_update' || state.modeSeen) return
  const nextMode = firstString(update.currentModeId, update.modeId, update.current_mode_id)
  if (nextMode === undefined) return
  state.mode ??= nextMode
  state.modeSeen = true
}

function applyConfigOptionEntry(
  state: LiveControlsAccumulator,
  value: unknown,
): { foundEffort: boolean; foundMode: boolean } {
  let foundEffort = false
  let foundMode = false
  if (!state.effortSeen) {
    const thought = categoryOption(value, 'thought_level')
    if (thought !== undefined) {
      foundEffort = true
      state.effort ??= thought.current
      state.effortOptions ??= thought.options
    }
  }
  if (!state.modeSeen) {
    const modeItem = categoryOption(value, 'mode')
    if (modeItem !== undefined) {
      foundMode = true
      state.mode ??= modeItem.current
      if (modeItem.options !== undefined && modeItem.options.length > 0)
        state.modeOptions ??= modeItem.options
    }
  }
  return { foundEffort, foundMode }
}

function applyConfigUpdate(state: LiveControlsAccumulator, update: Record<string, unknown>) {
  if (
    update.sessionUpdate !== 'config_options_update' &&
    update.sessionUpdate !== 'config_option_update'
  )
    return
  const fullOptions = configOptions(update)
  const options = fullOptions ?? [update.configOption ?? update.config_option]
  let foundEffort = false
  let foundMode = false
  for (const value of options) {
    const found = applyConfigOptionEntry(state, value)
    foundEffort = foundEffort || found.foundEffort
    foundMode = foundMode || found.foundMode
  }
  if (!foundEffort && fullOptions !== undefined) state.effortOptions ??= []
  if (foundEffort || fullOptions !== undefined) state.effortSeen = true
  if (foundMode) state.modeSeen = true
}

export function liveControlValues(
  events: readonly SessionEvent[],
  logicalId?: string,
): {
  model?: string
  effort?: string
  effortOptions?: SessionConfigChoice[]
  mode?: string
  modeOptions?: SessionConfigChoice[]
  nextTurn?: NextTurnSettings
} {
  const state: LiveControlsAccumulator = { effortSeen: false, modeSeen: false }
  for (
    let index = events.length - 1;
    index >= 0 &&
    (state.model === undefined ||
      !state.effortSeen ||
      !state.modeSeen ||
      state.nextTurn === undefined);
    index -= 1
  ) {
    const event = events[index]
    if (
      (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') ||
      !scopedRoot(event, logicalId)
    )
      continue
    const update = record(event.update)
    if (update === null) continue
    applyModelUpdate(state, update)
    applyModeUpdate(state, update)
    applyConfigUpdate(state, update)
    applyNextTurnUpdate(state, update, event.seq)
  }
  return {
    model: state.model,
    effort: state.effort,
    effortOptions: state.effortOptions,
    mode: state.mode,
    modeOptions: state.modeOptions,
    nextTurn: state.nextTurn,
  }
}
