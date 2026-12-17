import { useId } from 'react'

import type { FormField } from './formProjection'

export function SecretFormField({ field }: { field: FormField }) {
  const id = useId()
  const label = field.title ?? field.name
  const options =
    field.kind === 'boolean' ? (
      <>
        <option value="true">Yes</option>
        <option value="false">No</option>
      </>
    ) : (
      field.choices.map((choice, index) => {
        const text = choice.label || choice.value || '(empty)'
        const detail = typeof choice.description === 'string' && choice.description.trim() !== '' ? ` — ${choice.description.trim()}` : ''
        return (
          <option key={index} value={String(index)}>
            {text}{detail}
          </option>
        )
      })
    )
  return (
    <div className="secret-form-field">
      <label htmlFor={id}>
        {label}
        {field.required ? ' (required)' : ''}
      </label>
      {typeof field.description === 'string' && field.description.trim() !== '' && (
        <p className="field-description">{field.description}</p>
      )}
      {field.kind === 'boolean' || field.kind === 'array' || field.choices.length !== 0 ? (
        <select
          id={id}
          name={field.name}
          multiple={field.kind === 'array'}
          defaultValue={field.kind === 'array' ? [] : ''}
          required={field.required && field.kind !== 'array'}
        >
          {field.kind !== 'array' && <option value="">Select an option</option>}
          {options}
        </select>
      ) : (
        <input
          id={id}
          name={field.name}
          type={field.kind === 'string' ? 'text' : 'number'}
          step={field.kind === 'string' ? undefined : field.kind === 'integer' ? '1' : 'any'}
          required={field.required && field.kind !== 'string'}
        />
      )}
    </div>
  )
}
