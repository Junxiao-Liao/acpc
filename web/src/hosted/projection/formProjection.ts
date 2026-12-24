import { record } from './activityProjection'
import type { SessionEvent } from '../types'

export type FieldKind = 'string' | 'integer' | 'number' | 'boolean' | 'array'
export type FormChoice = { value: string; label: string; description?: string | null }
export type FormField = { name: string; kind: FieldKind; required: boolean; title: string | null; description?: string | null; choices: FormChoice[] }
export type FormRequest = { id: string; message: string }
export type FormView = { card: { decision_id: string; message: string }; fields: FormField[] }
export type Value = string | string[] | number | boolean
export type FormDecision = { action: 'decline' | 'cancel' } | { action: 'accept'; content: Record<string, Value> }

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

export function formContent(fields: FormField[], data: FormData): Record<string, Value> | null {
  const entries: [string, Value][] = []
  for (const field of fields) {
    if (field.kind === 'array') {
      const values: string[] = []
      for (const index of data.getAll(field.name)) {
        const choice = field.choices[Number(index)]
        if (choice === undefined) return null
        values.push(choice.value)
      }
      if (values.length > 0 || field.required) entries.push([field.name, values])
      continue
    }
    const raw = data.get(field.name)
    if (typeof raw !== 'string') return null
    if (raw === '' && (!field.required || field.kind !== 'string' || field.choices.length > 0)) {
      if (field.required) return null
      continue
    }
    let value: Value | undefined
    if (field.kind === 'string') value = field.choices.length === 0 ? raw : field.choices[Number(raw)]?.value
    else if (field.kind === 'boolean') value = raw === 'true' ? true : raw === 'false' ? false : undefined
    else {
      const parsed = Number(raw)
      if (Number.isFinite(parsed) && (field.kind !== 'integer' || Number.isSafeInteger(parsed))) value = parsed
    }
    if (value === undefined) return null
    entries.push([field.name, value])
  }
  return Object.fromEntries(entries)
}
