import { STRINGS } from '../../strings'
import type { Harness } from '../api'

type HarnessDefaultsSectionProps = {
  harnesses: Harness[]
  drafts: Record<string, string>
  setDrafts: (updater: (current: Record<string, string>) => Record<string, string>) => void
  busy: boolean
  busyAction: string | null
  probeHarnessModels: (item: Harness) => Promise<void>
  saveHarnessDefaultModel: (item: Harness) => Promise<void>
}

export function HarnessDefaultsSection({
  harnesses,
  drafts,
  setDrafts,
  busy,
  busyAction,
  probeHarnessModels,
  saveHarnessDefaultModel,
}: HarnessDefaultsSectionProps) {
  return (
    <div className="nav-group">
      <p className="muted-block">{STRINGS.settings.fusion.defaultsIntro}</p>
      <ul className="nav-list">
        {harnesses.map((item) => {
          const listId = `harness-default-models-${item.id}`
          const models = item.models ?? []
          return (
            <li key={item.id} className="model-field-row">
              <strong>{item.id}</strong>
              <input
                aria-label={STRINGS.settings.fusion.defaultModelAria(item.id)}
                list={listId}
                value={drafts[item.id] ?? ''}
                placeholder={
                  models.length > 0
                    ? STRINGS.settings.fusion.cachedModelsPlaceholder(models.length)
                    : STRINGS.settings.fusion.agentDefault
                }
                onChange={(event) =>
                  setDrafts((current) => ({
                    ...current,
                    [item.id]: event.currentTarget.value,
                  }))
                }
              />
              <datalist id={listId}>
                {models.map((model) => (
                  <option key={model.id} value={model.id}>
                    {model.name !== model.id
                      ? STRINGS.settings.fusion.modelDisplayName(model.name, model.id)
                      : model.id}
                  </option>
                ))}
              </datalist>
              <button
                type="button"
                className="quiet-button"
                disabled={busy}
                onClick={() => void probeHarnessModels(item)}
              >
                {busyAction === `probe:${item.id}`
                  ? STRINGS.settings.fusion.probing
                  : STRINGS.settings.fusion.probeButton(models.length)}
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void saveHarnessDefaultModel(item)}
              >
                {busyAction === `model:${item.id}`
                  ? STRINGS.settings.fusion.saving
                  : STRINGS.common.actions.save}
              </button>
            </li>
          )
        })}
      </ul>
    </div>
  )
}
