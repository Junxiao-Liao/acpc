import { STRINGS } from '../../../strings'
import type { FormField, Question } from './questionFields'

type Value = string | string[] | number | boolean
type Content = Readonly<Record<string, Value>>
export type FormDecision = { action: 'decline' | 'cancel' } | { action: 'accept'; content: Content }

export type Answers = Readonly<Record<string, readonly string[]>>

export const OWN_ANSWER = 'own-answer'

const MOST_ANSWER_KILOBYTES = 256

const NOTHING: Content = {}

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

const asContent = (field: FormField, value: Value | undefined): Content | undefined =>
  value === undefined ? undefined : { [field.name]: value }

function givenContent(
  field: FormField,
  given: readonly string[],
  required: boolean,
): Content | undefined {
  if (field.kind === 'array')
    return given.length > 0 || required ? { [field.name]: chosenValues(field, given) } : NOTHING
  const raw = given[0] ?? ''
  const mayBeEmpty = field.kind === 'string' && field.choices.length === 0
  if (raw !== '' || (required && mayBeEmpty)) return asContent(field, valueFrom(field, raw))
  return required ? undefined : NOTHING
}

const textIn = (answers: Answers, field: FormField | undefined): string =>
  field === undefined ? '' : (answers[field.name]?.[0] ?? '').trim()

export function answerTo({ field, ownAnswer }: Question, answers: Answers): Content | undefined {
  const given = answers[field.name] ?? []
  if (ownAnswer === undefined || !given.includes(OWN_ANSWER))
    return givenContent(field, given, field.required)
  const own = textIn(answers, ownAnswer)
  if (own === '') return undefined
  const chosen = given.filter((value) => value !== OWN_ANSWER)
  return { ...givenContent(field, chosen, false), [ownAnswer.name]: own }
}

export function answerTooLong(decision: FormDecision): string | undefined {
  if (decision.action !== 'accept') return undefined
  const bytes = new TextEncoder().encode(JSON.stringify(decision.content)).length
  const kilobytes = Math.ceil(bytes / 1024)
  return kilobytes > MOST_ANSWER_KILOBYTES
    ? STRINGS.chat.forms.answerTooLong(kilobytes, MOST_ANSWER_KILOBYTES)
    : undefined
}

export const unansweredQuestion = (questions: readonly Question[], answers: Answers): number =>
  questions.findIndex((question) => answerTo(question, answers) === undefined)

export const needsAnyAnswer = (questions: readonly Question[], answers: Answers): boolean =>
  questions.some(({ ownAnswer, note }) => (ownAnswer ?? note) !== undefined) &&
  questions.every((question) => answerTo(question, answers) === NOTHING)

export const formContent = (questions: readonly Question[], answers: Answers): Content =>
  Object.assign(
    {},
    ...questions.map((question) => {
      const note = textIn(answers, question.note)
      return {
        ...answerTo(question, answers),
        ...(question.note !== undefined && note !== '' ? { [question.note.name]: note } : {}),
      }
    }),
  )

function presetFor(field: FormField): readonly string[] {
  const { default: preset, choices } = field
  if (preset === undefined || preset === null) return []
  if (Array.isArray(preset))
    return choices.flatMap(({ value }, index) => (preset.includes(value) ? String(index) : []))
  if (choices.length === 0) return [String(preset)]
  const index = choices.findIndex(({ value }) => value === preset)
  return index < 0 ? [] : [String(index)]
}

export const presetAnswers = (fields: readonly FormField[]): Answers =>
  Object.fromEntries(
    fields.flatMap((field) => {
      const preset = presetFor(field)
      return preset.length === 0 ? [] : [[field.name, preset]]
    }),
  )
