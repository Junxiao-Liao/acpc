import { record } from '../../conversation/timeline/values'
import type { SessionEvent } from '../../conversation/types'

type FieldKind = 'string' | 'integer' | 'number' | 'boolean' | 'array'
type FormChoice = { value: string; label: string; description?: string | null }
type PartOfQuestion = { question: string; part: 'own_answer' | 'note' }
export type FormField = {
  name: string
  kind: FieldKind
  required: boolean
  title: string | null
  description?: string | null
  choices: FormChoice[]
  default?: unknown
  part_of?: PartOfQuestion
}
export type Question = { field: FormField; ownAnswer?: FormField; note?: FormField }
export type FormRequest = { id: string; message: string }
export type FormView = { card: { decision_id: string; message: string }; fields: FormField[] }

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

export function questionsIn(fields: readonly FormField[]): Question[] {
  const partOf = (question: FormField, part: PartOfQuestion['part']) =>
    fields.find(({ part_of }) => part_of?.question === question.name && part_of.part === part)
  return fields
    .filter((field) => field.part_of === undefined)
    .map((field) => ({
      field,
      ownAnswer: partOf(field, 'own_answer'),
      note: partOf(field, 'note'),
    }))
}
