import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import { useHarnessModels } from './useHarnessModels'

type HarnessModelsFormProps = {
  harnesses: Harness[]
  onSaved: () => Promise<void>
}

export function HarnessModelsForm({ harnesses, onSaved }: HarnessModelsFormProps) {
  const { drafts, setDraft, busyAction, status, loadModels, saveDefaultModel } = useHarnessModels(
    harnesses,
    onSaved,
  )
  const busy = busyAction !== null
  return (
    <>
      <ul className="nav-list">
        {harnesses.map((item) => {
          const listId = `harness-default-models-${item.id}`
          const models = item.models ?? []
          return (
            <li key={item.id} className="model-field-row">
              <strong>{item.id}</strong>
              <input
                aria-label={STRINGS.settings.tiers.defaultModelOf(item.id)}
                list={listId}
                value={drafts[item.id] ?? ''}
                placeholder={STRINGS.settings.tiers.modelPlaceholder}
                onChange={(event) => setDraft(item.id, event.currentTarget.value)}
              />
              <datalist id={listId}>
                {models.map((model) => (
                  <option key={model.id} value={model.id}>
                    {model.name}
                  </option>
                ))}
              </datalist>
              <button
                type="button"
                className="quiet-button"
                disabled={busy}
                onClick={() => void loadModels(item)}
              >
                {busyAction === `load:${item.id}`
                  ? STRINGS.settings.tiers.loadingModels
                  : STRINGS.settings.tiers.loadModels}
              </button>
              <button type="button" disabled={busy} onClick={() => void saveDefaultModel(item)}>
                {busyAction === `save:${item.id}`
                  ? STRINGS.settings.tiers.saving
                  : STRINGS.common.actions.save}
              </button>
            </li>
          )
        })}
      </ul>
      {status !== '' && (
        <p role="status" className="muted-block">
          {status}
        </p>
      )}
    </>
  )
}
