import { record } from './activityProjection'
import type { SessionConfigChoice, SessionControls, SessionEvent } from './types'

export type ThoughtLevelControl = {
  current?: string
  options: SessionConfigChoice[]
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

function thoughtOption(value: unknown): { current?: string; options?: SessionConfigChoice[] } | undefined {
  const option = record(value)
  if (option?.category !== 'thought_level') return undefined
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

export function liveControlValues(events: readonly SessionEvent[], logicalId?: string): { model?: string; effort?: string; effortOptions?: SessionConfigChoice[] } {
  let model: string | undefined
  let effort: string | undefined
  let effortOptions: SessionConfigChoice[] | undefined
  let effortSeen = false
  for (let index = events.length - 1; index >= 0 && (model === undefined || !effortSeen); index -= 1) {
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
    if (update.sessionUpdate !== 'config_options_update' && update.sessionUpdate !== 'config_option_update') continue
    const fullOptions = configOptions(update)
    const options = fullOptions ?? [update.configOption ?? update.config_option]
    let found = false
    for (const value of options) {
      const thought = thoughtOption(value)
      if (thought === undefined) continue
      found = true
      effort ??= thought.current
      effortOptions ??= thought.options
      break
    }
    if (!found && fullOptions !== undefined) effortOptions ??= []
    if (found || fullOptions !== undefined) effortSeen = true
  }
  return { model, effort, effortOptions }
}
