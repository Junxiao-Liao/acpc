import { useId } from 'react'
import { STRINGS } from '../../strings'
import type { FormField } from '../projection/formProjection'

function buildChoiceOptions(field: FormField) {
  if (field.kind === 'boolean') {
    return (
      <>
        <option value="true">{STRINGS.chat.forms.yes}</option>
        <option value="false">{STRINGS.chat.forms.no}</option>
      </>
    )
  }
  const counts = new Map<string, number>()
  return field.choices.map((choice, index) => {
    const base = `${choice.value}\0${choice.label}`
    const count = (counts.get(base) ?? 0) + 1
    counts.set(base, count)
    const text = choice.label || choice.value || STRINGS.chat.forms.emptyChoice
    const detail =
      typeof choice.description === 'string' && choice.description.trim() !== ''
        ? STRINGS.chat.forms.choiceDescription(choice.description.trim())
        : ''
    return (
      <option key={`${base}\0${count}`} value={String(index)}>
        {text}
        {detail}
      </option>
    )
  })
}

function fieldInputStep(kind: FormField['kind']): string | undefined {
  if (kind === 'string') return undefined
  return kind === 'integer' ? '1' : 'any'
}

export function SecretFormField({ field }: { field: FormField }) {
  const id = useId()
  const label = field.title ?? field.name
  const useSelect = field.kind === 'boolean' || field.kind === 'array' || field.choices.length !== 0
  const hasDescription = typeof field.description === 'string' && field.description.trim() !== ''
  return (
    <div className="secret-form-field">
      <label htmlFor={id}>
        {label}
        {field.required ? STRINGS.chat.forms.requiredSuffix : ''}
      </label>
      {hasDescription && <p className="field-description">{field.description}</p>}
      {useSelect ? (
        <select
          id={id}
          name={field.name}
          multiple={field.kind === 'array'}
          defaultValue={field.kind === 'array' ? [] : ''}
          required={field.required && field.kind !== 'array'}
        >
          {field.kind !== 'array' && <option value="">{STRINGS.chat.forms.selectOption}</option>}
          {buildChoiceOptions(field)}
        </select>
      ) : (
        <input
          id={id}
          name={field.name}
          type={field.kind === 'string' ? 'text' : 'number'}
          step={fieldInputStep(field.kind)}
          required={field.required && field.kind !== 'string'}
        />
      )}
    </div>
  )
}
