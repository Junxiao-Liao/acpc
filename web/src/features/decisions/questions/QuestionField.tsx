import { TextArea } from '../../../interface/fields/TextArea'
import { TextField } from '../../../interface/fields/TextField'
import { STRINGS } from '../../../strings'
import { firstText } from '../../conversation/timeline/values'
import { type ChoiceRow, ChoiceRows } from './ChoiceRows'
import { NoteField } from './NoteField'
import type { OwnAnswer } from './OwnAnswerRow'
import { type Answers, OWN_ANSWER } from './questionAnswers'
import { type FormField, hasChoices, type Question } from './questionFields'

const TEXT = STRINGS.chat.forms

const YES_OR_NO: readonly ChoiceRow[] = [
  { value: 'true', label: TEXT.yes },
  { value: 'false', label: TEXT.no },
]

const rowsOf = (field: FormField): readonly ChoiceRow[] =>
  field.kind === 'boolean'
    ? YES_OR_NO
    : field.choices.map((choice, index) => ({
        value: String(index),
        label: firstText(choice.label, choice.value) ?? TEXT.emptyChoice,
        description: firstText(choice.description),
      }))

const fieldTitle = (field: FormField): string => firstText(field.title) ?? field.name

const withOwnAnswer = (given: readonly string[], several: boolean): readonly string[] => {
  if (given.includes(OWN_ANSWER)) return given
  return several ? [...given, OWN_ANSWER] : [OWN_ANSWER]
}

type QuestionProps = {
  question: Question
  answers: Answers
  disabled: boolean
  onAnswer: (given: Answers) => void
}

type Heading = { title: string; repeated: boolean; detail?: string }

function headingOf({ field, ownAnswer }: Question, asked: string): Heading {
  const title = fieldTitle(field)
  const skippable = !field.required && ownAnswer === undefined
  const detail = firstText(field.description) ?? (skippable ? TEXT.optional : undefined)
  return { title, repeated: title === asked, detail }
}

function TypedQuestion({
  question: { field },
  heading: { title, repeated, detail },
  answers,
  disabled,
  onAnswer,
}: QuestionProps & { heading: Heading }) {
  const typed = {
    label: title,
    hideLabel: repeated,
    detail,
    value: answers[field.name]?.[0] ?? '',
    disabled,
    autoComplete: 'off',
  }
  const write = (text: string) => onAnswer({ [field.name]: [text] })
  return field.kind === 'string' ? (
    <TextArea {...typed} startsWithOneLine onChange={(event) => write(event.currentTarget.value)} />
  ) : (
    <TextField
      {...typed}
      type="number"
      step={field.kind === 'integer' ? 1 : 'any'}
      onChange={(event) => write(event.currentTarget.value)}
    />
  )
}

function ChoiceQuestion({
  question: { field, ownAnswer, note },
  heading: { title, repeated, detail },
  answers,
  disabled,
  onAnswer,
}: QuestionProps & { heading: Heading }) {
  const given = answers[field.name] ?? []
  const several = field.kind === 'array'
  const own: OwnAnswer | undefined = ownAnswer && {
    text: answers[ownAnswer.name]?.[0] ?? '',
    write: (text) =>
      onAnswer({ [field.name]: withOwnAnswer(given, several), [ownAnswer.name]: [text] }),
  }
  return (
    <div>
      {!repeated && <p className="font-medium wrap-anywhere">{title}</p>}
      {detail !== undefined && (
        <p className="text-meta text-text-tertiary wrap-anywhere">{detail}</p>
      )}
      <div className={repeated && detail === undefined ? undefined : 'pt-2'}>
        <ChoiceRows
          label={title}
          rows={rowsOf(field)}
          own={own}
          several={several}
          chosen={given}
          disabled={disabled}
          onChange={(chosen) => onAnswer({ [field.name]: chosen })}
        />
      </div>
      {note !== undefined && (
        <NoteField
          text={answers[note.name]?.[0] ?? ''}
          disabled={disabled}
          write={(text) => onAnswer({ [note.name]: [text] })}
        />
      )}
    </div>
  )
}

export function QuestionField({ asked, ...props }: QuestionProps & { asked: string }) {
  const heading = headingOf(props.question, asked)
  return hasChoices(props.question.field) ? (
    <ChoiceQuestion {...props} heading={heading} />
  ) : (
    <TypedQuestion {...props} heading={heading} />
  )
}
