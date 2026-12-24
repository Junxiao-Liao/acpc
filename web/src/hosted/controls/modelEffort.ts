import { record } from '../projection/activityProjection'
import type { SessionConfigChoice, SessionControls, SessionEvent } from '../types'
import { STRINGS } from '../../strings'

export type ThoughtLevelControl = {
  current?: string
  options: SessionConfigChoice[]
}

export const CLIENT_MODE_OPTIONS: SessionConfigChoice[] = [
  { value: 'manual', name: STRINGS.settings.executionModes.manual.name, description: STRINGS.settings.executionModes.manual.description },
  { value: 'allow_edits', name: STRINGS.settings.executionModes.allowEdits.name, description: STRINGS.settings.executionModes.allowEdits.description },
  { value: 'auto', name: STRINGS.settings.executionModes.auto.name, description: STRINGS.settings.executionModes.auto.description },
  { value: 'bypass', name: STRINGS.settings.executionModes.bypass.name, description: STRINGS.settings.executionModes.bypass.description },
]

type ModeChoiceCarrier = SessionControls & { mode_choices?: SessionConfigChoice[] }

export function modeControl(controls: SessionControls | undefined): ThoughtLevelControl {
  const resolved = (controls as ModeChoiceCarrier | undefined)?.mode_choices
  if (Array.isArray(resolved) && resolved.length > 0) {
    const option = (controls?.config_options ?? []).find((item) => item.category === 'mode' && item.kind.type === 'select')
    const current = option !== undefined && option.kind.type === 'select' ? option.kind.current_value : undefined
    return { current, options: resolved }
  }
  const option = (controls?.config_options ?? []).find((item) => item.category === 'mode' && item.kind.type === 'select')
  if (option !== undefined && option.kind.type === 'select' && option.kind.options.length > 0) {
    return { current: option.kind.current_value, options: option.kind.options }
  }
  return {
    current: undefined,
    options: CLIENT_MODE_OPTIONS.filter((option) => option.value !== 'auto'),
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
  const option = (controls?.config_options ?? []).find((item) => item.category === 'thought_level' && item.kind.type === 'select')
  if (option === undefined || option.kind.type !== 'select') return { options: [] }
  return { current: option.kind.current_value, options: option.kind.options }
}

export function controlsWithThoughtLevel(controls: SessionControls, thoughtLevel: string): SessionControls {
  return {
    ...controls,
    config_options: (controls.config_options ?? []).map((option) => {
      if (option.category !== 'thought_level' || option.kind.type !== 'select') return option
      return { ...option, kind: { ...option.kind, current_value: thoughtLevel } }
    }),
  }
}

function scopedRoot(event: SessionEvent, logicalId: string | undefined): boolean {
  return typeof event.session_id !== 'string' || event.session_id === '' || event.session_id === logicalId
}

function collectConfigChoices(items: readonly unknown[], inheritedGroup?: string, out: SessionConfigChoice[] = []): SessionConfigChoice[] {
  for (const value of items) {
    const item = record(value)
    if (item === null) continue
    const nested = Array.isArray(item.options) ? item.options : undefined
    const ownGroup = typeof item.groupId === 'string' && item.groupId !== ''
      ? item.groupId
      : typeof item.group === 'string' && item.group !== ''
        ? item.group
        : nested !== undefined && typeof item.name === 'string' && item.name !== ''
          ? item.name
          : undefined
    const group = ownGroup ?? inheritedGroup
    if (nested !== undefined) {
      collectConfigChoices(nested, group, out)
      continue
    }
    const choiceValue = typeof item.value === 'string'
      ? item.value
      : typeof item.modelId === 'string'
        ? item.modelId
        : typeof item.id === 'string'
          ? item.id
          : undefined
    if (choiceValue === undefined || choiceValue === '' || out.some((choice) => choice.value === choiceValue)) continue
    const name = typeof item.name === 'string' && item.name !== '' ? item.name : choiceValue
    const description = typeof item.description === 'string' && item.description !== '' ? item.description : undefined
    out.push({ value: choiceValue, name, ...(description !== undefined ? { description } : {}), ...(group !== undefined ? { group } : {}) })
  }
  return out
}

function categoryOption(value: unknown, category: string): { current?: string; options?: SessionConfigChoice[] } | undefined {
  const option = record(value)
  if (option?.category !== category) return undefined
  const kind = record(option.kind)
  const current = typeof option.currentValue === 'string'
    ? option.currentValue
    : typeof option.current_value === 'string'
      ? option.current_value
      : typeof kind?.current_value === 'string'
        ? kind.current_value
        : typeof kind?.currentValue === 'string'
          ? kind.currentValue
          : undefined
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

export function liveControlValues(events: readonly SessionEvent[], logicalId?: string): {
  model?: string
  effort?: string
  effortOptions?: SessionConfigChoice[]
  mode?: string
  modeOptions?: SessionConfigChoice[]
} {
  let model: string | undefined
  let effort: string | undefined
  let effortOptions: SessionConfigChoice[] | undefined
  let effortSeen = false
  let mode: string | undefined
  let modeOptions: SessionConfigChoice[] | undefined
  let modeSeen = false
  for (let index = events.length - 1; index >= 0 && (model === undefined || !effortSeen || !modeSeen); index -= 1) {
    const event = events[index]
    if ((event.kind !== 'agent_update' && event.kind !== 'orchestration_update') || !scopedRoot(event, logicalId)) continue
    const update = record(event.update)
    if (update === null) continue
    if (update.sessionUpdate === 'current_model_update') {
      if (typeof update.currentModelId === 'string') model ??= update.currentModelId
      else if (typeof update.modelId === 'string') model ??= update.modelId
      else if (typeof update.current_model_id === 'string') model ??= update.current_model_id
      else {
        const models = record(update.models)
        if (typeof models?.currentModelId === 'string') model ??= models.currentModelId
      }
    }
    if (update.sessionUpdate === 'current_mode_update') {
      const nextMode = typeof update.currentModeId === 'string'
        ? update.currentModeId
        : typeof update.modeId === 'string'
          ? update.modeId
          : typeof update.current_mode_id === 'string'
            ? update.current_mode_id
            : undefined
      if (nextMode !== undefined) {
        mode ??= nextMode
        modeSeen = true
      }
    }
    if (update.sessionUpdate !== 'config_options_update' && update.sessionUpdate !== 'config_option_update') continue
    const fullOptions = configOptions(update)
    const options = fullOptions ?? [update.configOption ?? update.config_option]
    let foundEffort = false
    let foundMode = false
    for (const value of options) {
      if (!effortSeen) {
        const thought = categoryOption(value, 'thought_level')
        if (thought !== undefined) {
          foundEffort = true
          effort ??= thought.current
          effortOptions ??= thought.options
        }
      }
      if (!modeSeen) {
        const modeItem = categoryOption(value, 'mode')
        if (modeItem !== undefined) {
          foundMode = true
          mode ??= modeItem.current
          if (modeItem.options !== undefined && modeItem.options.length > 0) modeOptions ??= modeItem.options
        }
      }
    }
    if (!foundEffort && fullOptions !== undefined) effortOptions ??= []
    if (foundEffort || fullOptions !== undefined) effortSeen = true
    if (foundMode) modeSeen = true
  }
  return { model, effort, effortOptions, mode, modeOptions }
}
