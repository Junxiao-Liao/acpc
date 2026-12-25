import { useId } from 'react'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import type { Composition } from './tierSetup'
import { effortOptions } from './tierSetup'

type CompositionFieldsProps = {
  name: string
  harnesses: Harness[]
  value: Composition
  onChange: (change: Partial<Composition>) => void
}

export function CompositionFields({ name, harnesses, value, onChange }: CompositionFieldsProps) {
  const modelListId = useId()
  const harness = harnesses.find((item) => item.id === value.harness_id)
  const models = harness?.models ?? []
  const options = effortOptions(harness, value.model_id)
  const effort = value.effort ?? ''
  const offered = options.some((option) => option.value === effort)
  const defaultModel = harness?.default_model

  return (
    <>
      <select
        aria-label={STRINGS.settings.tiers.harnessOf(name)}
        value={value.harness_id}
        onChange={(event) =>
          onChange({ harness_id: event.currentTarget.value, model_id: null, effort: null })
        }
      >
        {harness === undefined && <option value={value.harness_id}>{value.harness_id}</option>}
        {harnesses.map((item) => (
          <option key={item.id} value={item.id}>
            {item.id}
          </option>
        ))}
      </select>
      <input
        aria-label={STRINGS.settings.tiers.modelOf(name)}
        list={modelListId}
        value={value.model_id ?? ''}
        placeholder={
          defaultModel
            ? STRINGS.settings.tiers.defaultModel(defaultModel)
            : STRINGS.settings.tiers.modelPlaceholder
        }
        onChange={(event) =>
          onChange({
            model_id: event.currentTarget.value === '' ? null : event.currentTarget.value,
          })
        }
      />
      <datalist id={modelListId}>
        {models.map((item) => (
          <option key={item.id} value={item.id}>
            {item.name}
          </option>
        ))}
      </datalist>
      <select
        aria-label={STRINGS.settings.tiers.effortOf(name)}
        value={effort}
        disabled={options.length === 0 && effort === ''}
        onChange={(event) =>
          onChange({ effort: event.currentTarget.value === '' ? null : event.currentTarget.value })
        }
      >
        <option value="">{STRINGS.settings.tiers.defaultEffort}</option>
        {effort !== '' && !offered && <option value={effort}>{effort}</option>}
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.name}
          </option>
        ))}
      </select>
    </>
  )
}
