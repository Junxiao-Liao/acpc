import { STRINGS } from '../../strings'
import type { Harness } from '../api'

type TierRowProps = {
  inputPrefix: string
  harnessLabel: string
  modelLabel: string
  effortLabel: string
  harnesses: Harness[]
  harnessId: string
  model: string
  effort: string
  busy: boolean
  busyAction: string | null
  inheritedPlaceholder: (id: string) => string
  effortOptionsFor: (harnessId: string, modelId: string) => NonNullable<Harness['effort_options']>
  onHarnessChange: (value: string) => void
  onModelChange: (value: string) => void
  onEffortChange: (value: string) => void
  probeHarnessModels: (item: Harness) => Promise<void>
}

export function TierRow({
  inputPrefix,
  harnessLabel,
  modelLabel,
  effortLabel,
  harnesses,
  harnessId,
  model,
  effort,
  busy,
  busyAction,
  inheritedPlaceholder,
  effortOptionsFor,
  onHarnessChange,
  onModelChange,
  onEffortChange,
  probeHarnessModels,
}: TierRowProps) {
  const harness = harnesses.find((item) => item.id === harnessId)
  const models = harness?.models ?? []
  const modelListId = `${inputPrefix}-model-list`
  const options = effortOptionsFor(harnessId, model).filter((option) => option.value.trim() !== '')
  const hasCurrent = effort !== '' && options.some((option) => option.value === effort)

  return (
    <>
      <label htmlFor={inputPrefix}>{harnessLabel}</label>
      <select
        id={inputPrefix}
        value={harnessId}
        onChange={(event) => onHarnessChange(event.currentTarget.value)}
      >
        {harnesses.map((item) => (
          <option key={item.id} value={item.id}>
            {item.id}
          </option>
        ))}
      </select>
      <label htmlFor={`${inputPrefix}-model`}>
        {STRINGS.settings.fusion.tierModelLabel(modelLabel, harnessId)}
      </label>
      <div className="model-field-row">
        <input
          id={`${inputPrefix}-model`}
          list={modelListId}
          value={model}
          placeholder={inheritedPlaceholder(harnessId)}
          onChange={(event) => onModelChange(event.currentTarget.value)}
        />
        <datalist id={modelListId}>
          {models.map((item) => (
            <option key={item.id} value={item.id}>
              {item.name !== item.id
                ? STRINGS.settings.fusion.modelDisplayName(item.name, item.id)
                : item.id}
            </option>
          ))}
        </datalist>
        {harness !== undefined && (
          <button
            type="button"
            className="quiet-button"
            disabled={busy}
            onClick={() => void probeHarnessModels(harness)}
          >
            {busyAction === `probe:${harness.id}`
              ? STRINGS.settings.fusion.probing
              : STRINGS.settings.fusion.probeButton(models.length)}
          </button>
        )}
      </div>
      <label htmlFor={`${inputPrefix}-effort`}>
        {STRINGS.settings.fusion.tierEffortLabel(effortLabel, harnessId)}
      </label>
      <div className="model-field-row">
        <select
          id={`${inputPrefix}-effort`}
          value={effort}
          disabled={busy || (options.length === 0 && effort === '')}
          onChange={(event) => onEffortChange(event.currentTarget.value)}
        >
          <option value="">{STRINGS.settings.fusion.defaultEffort}</option>
          {effort !== '' && !hasCurrent && <option value={effort}>{effort}</option>}
          {options.map((option) => (
            <option key={option.value} value={option.value}>
              {option.name !== option.value
                ? STRINGS.settings.fusion.effortDisplayName(option.name, option.value)
                : option.name}
            </option>
          ))}
        </select>
      </div>
    </>
  )
}
