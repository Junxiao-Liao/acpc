import { Combobox } from '../../interface/fields/Combobox'
import { Select } from '../../interface/fields/Select'
import { STRINGS } from '../../strings'
import { useCloudTargets } from '../controls/useCloudTargets'

const USUAL = 'host-default'

const options = (names: readonly string[], chosen: string) => [
  { value: USUAL, label: STRINGS.home.hostDefault },
  ...[...new Set([...names, ...(chosen === '' ? [] : [chosen])])].map((name) => ({
    value: name,
    label: name,
  })),
]

export function TargetFields({
  harness,
  model,
  disabled = false,
  onChange,
}: {
  harness: string
  model: string
  disabled?: boolean
  onChange: (harness: string, model: string) => void
}) {
  const { targets, problem } = useCloudTargets()
  const known = targets?.targets ?? []
  const chosen = known.find((target) => target.harness === harness)
  return (
    <div className="flex flex-col gap-2">
      <Select
        label={STRINGS.settings.targets.harness}
        value={harness === '' ? USUAL : harness}
        disabled={disabled || targets === null}
        options={options(
          known.map((target) => target.harness),
          harness,
        )}
        onChange={(value) => {
          const next = known.find((target) => target.harness === value)
          if (value === USUAL) onChange('', '')
          else onChange(value, next?.default_model ?? next?.models[0] ?? '')
        }}
      />
      {harness !== '' && (
        <Combobox
          label={STRINGS.settings.targets.model}
          searchText={STRINGS.chat.modelSearch.searchModels}
          emptyText={STRINGS.chat.modelSearch.noMatchingModels}
          value={model === '' ? USUAL : model}
          disabled={disabled || targets === null}
          options={options(chosen?.models ?? [], model)}
          onChange={(value) => onChange(harness, value === USUAL ? '' : value)}
        />
      )}
      {problem !== undefined && <p className="text-meta text-text-tertiary">{problem}</p>}
    </div>
  )
}
