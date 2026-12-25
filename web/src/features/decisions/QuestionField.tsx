import { TextArea } from '../../interface/fields/TextArea'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import { firstText } from '../conversation/timeline/values'
import { type ChoiceRow, ChoiceRows } from './ChoiceRows'
import { type FormField, hasChoices } from './questionFields'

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

export const fieldTitle = (field: FormField): string => firstText(field.title) ?? field.name

export function QuestionField({
  field,
  asked,
  given,
  disabled,
  onChange,
}: {
  field: FormField
  asked: string
  given: readonly string[]
  disabled: boolean
  onChange: (given: readonly string[]) => void
}) {
  const title = fieldTitle(field)
  const repeated = title === asked
  const description = firstText(field.description)
  const optional = field.required ? undefined : TEXT.optional
  const typed = {
    label: title,
    hideLabel: repeated,
    detail: description ?? optional,
    value: given[0] ?? '',
    disabled,
    autoComplete: 'off',
  }
  if (!hasChoices(field))
    return field.kind === 'string' ? (
      <TextArea
        {...typed}
        className="min-h-9"
        onChange={(event) => onChange([event.currentTarget.value])}
      />
    ) : (
      <TextField
        {...typed}
        type="number"
        step={field.kind === 'integer' ? 1 : 'any'}
        onChange={(event) => onChange([event.currentTarget.value])}
      />
    )
  return (
    <div>
      {!repeated && <p className="font-medium wrap-anywhere">{title}</p>}
      {typed.detail !== undefined && (
        <p className="text-meta text-text-tertiary wrap-anywhere">{typed.detail}</p>
      )}
      <div className={repeated && typed.detail === undefined ? undefined : 'pt-2'}>
        <ChoiceRows
          label={title}
          rows={rowsOf(field)}
          several={field.kind === 'array'}
          chosen={given}
          disabled={disabled}
          onChange={onChange}
        />
      </div>
    </div>
  )
}
