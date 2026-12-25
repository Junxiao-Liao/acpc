import { record } from '../conversation/timeline/values'
import type { SessionEvent } from '../conversation/types'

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

export type Answers = Readonly<Record<string, readonly string[]>>

export function pendingForms(events: readonly SessionEvent[]): FormRequest[] {
  const pending = new Map<string, FormRequest>()
  for (const event of events) {
    if (event.kind === 'elicitation_requested') {
      const card = record(event.card)
      if (typeof card?.decision_id === 'string' && typeof card.message === 'string')
        pending.set(card.decision_id, { id: card.decision_id, message: card.message })
    } else if (event.kind === 'elicitation_resolved') pending.delete(String(event.decision_id))
  }
  return [...pending.values()]
}

export const hasChoices = (field: FormField): boolean =>
  field.kind === 'boolean' || field.kind === 'array' || field.choices.length > 0

function numberFrom(field: FormField, raw: string): number | undefined {
  const parsed = Number(raw)
  const usable = field.kind === 'integer' ? Number.isSafeInteger(parsed) : Number.isFinite(parsed)
  return usable ? parsed : undefined
}

function valueFrom(field: FormField, raw: string): Value | undefined {
  if (field.kind === 'boolean') return raw === 'true'
  if (field.kind === 'string')
    return field.choices.length === 0 ? raw : field.choices[Number(raw)]?.value
  return numberFrom(field, raw)
}

const chosenValues = (field: FormField, indexes: readonly string[]): string[] =>
  indexes.flatMap((index) => field.choices[Number(index)]?.value ?? [])

export function answerTo(field: FormField, answers: Answers): Value | 'skipped' | undefined {
  const given = answers[field.name] ?? []
  if (field.kind === 'array')
    return given.length > 0 || field.required ? chosenValues(field, given) : 'skipped'
  const raw = given[0] ?? ''
  const mayBeEmpty = field.kind === 'string' && field.choices.length === 0
  if (raw !== '' || (field.required && mayBeEmpty)) return valueFrom(field, raw)
  return field.required ? undefined : 'skipped'
}

export const unansweredField = (fields: readonly FormField[], answers: Answers): number =>
  fields.findIndex((field) => answerTo(field, answers) === undefined)

export function formContent(fields: readonly FormField[], answers: Answers): Record<string, Value> {
  return Object.fromEntries(
    fields.flatMap((field) => {
      const value = answerTo(field, answers)
      return value === undefined || value === 'skipped' ? [] : [[field.name, value]]
    }),
  )
}
