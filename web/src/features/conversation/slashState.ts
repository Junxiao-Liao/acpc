import type { SessionCommand, SessionEvent } from '../../hosted/types'

function objectRecord(value: unknown): Record<string, unknown> | undefined {
  return typeof value === 'object' && value !== null
    ? (value as Record<string, unknown>)
    : undefined
}

function nonEmptyField(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === 'string' && value !== '')
}

function parseCommands(value: unknown): SessionCommand[] | undefined {
  if (!Array.isArray(value)) return undefined
  const commands: SessionCommand[] = []
  for (const item of value) {
    const record = objectRecord(item)
    if (record === undefined || typeof record.name !== 'string' || record.name === '') continue
    const description = nonEmptyField(record.description)
    const inputHint = nonEmptyField(
      record.inputHint,
      record.input_hint,
      objectRecord(record.input)?.hint,
    )
    commands.push({
      name: record.name,
      ...(description !== undefined ? { description } : {}),
      ...(inputHint !== undefined ? { input_hint: inputHint } : {}),
    })
  }
  return commands
}

function scopedRoot(event: SessionEvent, logicalId: string | undefined): boolean {
  return (
    typeof event.session_id !== 'string' ||
    event.session_id === '' ||
    event.session_id === logicalId
  )
}

function latestHarnessBinding(
  events: readonly SessionEvent[],
  initialHarness: string | undefined,
): { harness: string | undefined; lastBindingIndex: number } {
  let harness = initialHarness
  let lastBindingIndex = -1
  for (const [index, event] of events.entries()) {
    if (event.kind !== 'harness_bound') continue
    const next = nonEmptyField(event.harness_id)
    if (next !== undefined) {
      harness = next
      lastBindingIndex = index
    }
  }
  return { harness, lastBindingIndex }
}

function commandsFromEvent(
  event: SessionEvent,
  logicalId: string | undefined,
): SessionCommand[] | undefined {
  if (
    (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') ||
    !scopedRoot(event, logicalId)
  )
    return undefined
  const update = objectRecord(event.update)
  if (update?.sessionUpdate !== 'available_commands_update') return undefined
  return parseCommands(update.availableCommands ?? update.available_commands)
}

export function projectSlashState(
  events: readonly SessionEvent[],
  initialCommands: readonly SessionCommand[] | undefined,
  initialHarness: string | undefined,
  logicalId: string | undefined,
): { commands: SessionCommand[]; harness?: string } {
  const { harness, lastBindingIndex } = latestHarnessBinding(events, initialHarness)
  const harnessChanged = initialHarness !== undefined && harness !== initialHarness
  let commands = harnessChanged ? [] : [...(initialCommands ?? [])]
  for (const event of events.slice(lastBindingIndex + 1)) {
    const parsed = commandsFromEvent(event, logicalId)
    if (parsed !== undefined) commands = parsed
  }
  return { commands, ...(harness !== undefined ? { harness } : {}) }
}
