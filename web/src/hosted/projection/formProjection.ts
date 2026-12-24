import type { SessionEvent } from '../types'
import { record } from './activityProjection'

export type FieldKind = 'string' | 'integer' | 'number' | 'boolean' | 'array'
export type FormChoice = { value: string; label: string; description?: string | null }
export type FormField = {
  name: string
  kind: FieldKind
  required: boolean
  title: string | null
  description?: string | null
  choices: FormChoice[]
}
export type FormRequest = { id: string; message: string }
export type FormView = { card: { decision_id: string; message: string }; fields: FormField[] }
export type Value = string | string[] | number | boolean
export type FormDecision =
  { action: 'decline' | 'cancel' } | { action: 'accept'; content: Record<string, Value> }

export function pendingForms(events: SessionEvent[]): FormRequest[] {
  const pending = new Map<string, FormRequest>()
  for (const event of events) {
    if (event.kind === 'elicitation_requested') {
      const card = record(event.card)
      if (typeof card?.decision_id === 'string' && typeof card.message === 'string') {
        pending.set(card.decision_id, { id: card.decision_id, message: card.message })
      }
    } else if (event.kind === 'elicitation_resolved' && typeof event.decision_id === 'string') {
      pending.delete(event.decision_id)
    }
  }
  return [...pending.values()]
}

function readArrayField(field: FormField, data: FormData): [string, Value] | 'skip' | null {
  const values: string[] = []
  for (const index of data.getAll(field.name)) {
    const choice = field.choices[Number(index)]
    if (choice === undefined) return null
    values.push(choice.value)
  }
  return values.length > 0 || field.required ? [field.name, values] : 'skip'
}

function parseFieldValue(field: FormField, raw: string): Value | undefined {
  if (field.kind === 'string')
    return field.choices.length === 0 ? raw : field.choices[Number(raw)]?.value
  if (field.kind === 'boolean') return raw === 'true' ? true : raw === 'false' ? false : undefined
  const parsed = Number(raw)
  return Number.isFinite(parsed) && (field.kind !== 'integer' || Number.isSafeInteger(parsed))
    ? parsed
    : undefined
}

function readScalarField(field: FormField, data: FormData): [string, Value] | 'skip' | null {
  const raw = data.get(field.name)
  if (typeof raw !== 'string') return null
  if (raw === '' && (!field.required || field.kind !== 'string' || field.choices.length > 0)) {
    return field.required ? null : 'skip'
  }
  const value = parseFieldValue(field, raw)
  return value === undefined ? null : [field.name, value]
}

export function formContent(fields: FormField[], data: FormData): Record<string, Value> | null {
  const entries: [string, Value][] = []
  for (const field of fields) {
    const parsed =
      field.kind === 'array' ? readArrayField(field, data) : readScalarField(field, data)
    if (parsed === null) return null
    if (parsed !== 'skip') entries.push(parsed)
  }
  return Object.fromEntries(entries)
}
