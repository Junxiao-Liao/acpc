import type { FormEvent } from 'react'
import { STRINGS } from '../../strings'
import type { SessionModel } from '../api'

type HarnessFormModalProps = {
  editingId: string | null
  derivedId: string
  commandLine: string
  setCommandLine: (value: string) => void
  defaultModel: string
  setDefaultModel: (value: string) => void
  formModelOptions: SessionModel[]
  idOverride: string
  setIdOverride: (value: string) => void
  envText: string
  setEnvText: (value: string) => void
  loginText: string
  setLoginText: (value: string) => void
  consumerSub: boolean
  setConsumerSub: (value: boolean) => void
  showAdvanced: boolean
  setShowAdvanced: (value: boolean) => void
  probeStatus: string
  busy: boolean
  busyAction: string | null
  probeForm: () => Promise<void>
  saveForm: (event: FormEvent) => Promise<void>
  resetForm: () => void
}

export function HarnessFormModal({
  editingId,
  derivedId,
  commandLine,
  setCommandLine,
  defaultModel,
  setDefaultModel,
  formModelOptions,
  idOverride,
  setIdOverride,
  envText,
  setEnvText,
  loginText,
  setLoginText,
  consumerSub,
  setConsumerSub,
  showAdvanced,
  setShowAdvanced,
  probeStatus,
  busy,
  busyAction,
  probeForm,
  saveForm,
  resetForm,
}: HarnessFormModalProps) {
  return (
    <form className="create-form" onSubmit={(event) => void saveForm(event)}>
      <div className="panel-header-row">
        <strong>
          {editingId
            ? STRINGS.settings.harnesses.editHarnessTitle(editingId)
            : STRINGS.settings.harnesses.addCustom}
        </strong>
        {editingId && (
          <button type="button" className="quiet-button" disabled={busy} onClick={resetForm}>
            {STRINGS.settings.harnesses.cancelEdit}
          </button>
        )}
      </div>
      <label htmlFor="harness-cmd">
        {STRINGS.settings.harnesses.command}{' '}
        {derivedId !== '' && (
          <span className="muted-inline">{STRINGS.settings.harnesses.derivedId(derivedId)}</span>
        )}
      </label>
      <input
        id="harness-cmd"
        value={commandLine}
        placeholder={STRINGS.settings.harnesses.commandPlaceholder}
        onChange={(event) => setCommandLine(event.currentTarget.value)}
        required
      />
      <label htmlFor="harness-model">{STRINGS.settings.harnesses.defaultModelOptional}</label>
      <div className="model-field-row">
        <input
          id="harness-model"
          list="harness-form-models"
          value={defaultModel}
          placeholder={
            formModelOptions.length > 0
              ? STRINGS.settings.harnesses.discoveredModelsPlaceholder(formModelOptions.length)
              : STRINGS.settings.harnesses.defaultModelPlaceholder
          }
          onChange={(event) => setDefaultModel(event.currentTarget.value)}
        />
        <datalist id="harness-form-models">
          {formModelOptions.map((model) => (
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
          onClick={() => void probeForm()}
        >
          {busyAction === 'probe-form'
            ? STRINGS.settings.harnesses.probing
            : STRINGS.settings.harnesses.testDiscover}
        </button>
      </div>

      <details
        className="advanced-details"
        open={showAdvanced}
        onToggle={(event) => setShowAdvanced(event.currentTarget.open)}
      >
        <summary>{STRINGS.settings.harnesses.advancedOptions}</summary>
        <div className="create-form">
          <label htmlFor="harness-id">{STRINGS.settings.harnesses.harnessIdOverride}</label>
          <input
            id="harness-id"
            value={idOverride}
            placeholder={derivedId || STRINGS.settings.harnesses.harnessIdPlaceholder}
            onChange={(event) => setIdOverride(event.currentTarget.value)}
          />
          <label htmlFor="harness-env">{STRINGS.settings.harnesses.environmentLabel}</label>
          <textarea
            id="harness-env"
            rows={2}
            value={envText}
            placeholder={STRINGS.settings.harnesses.environmentPlaceholder}
            onChange={(event) => setEnvText(event.currentTarget.value)}
          />
          <label htmlFor="harness-login">{STRINGS.settings.harnesses.loginCommand}</label>
          <input
            id="harness-login"
            value={loginText}
            placeholder={STRINGS.settings.harnesses.loginCommandPlaceholder}
            onChange={(event) => setLoginText(event.currentTarget.value)}
          />
          <label>
            <input
              type="checkbox"
              checked={consumerSub}
              onChange={(event) => setConsumerSub(event.currentTarget.checked)}
            />{' '}
            {STRINGS.settings.harnesses.consumerSubscription}
          </label>
        </div>
      </details>

      <div className="secret-tools">
        <button type="submit" disabled={busy}>
          {busyAction === 'save-form'
            ? STRINGS.settings.harnesses.saving
            : editingId
              ? STRINGS.settings.harnesses.updateHarness
              : STRINGS.settings.harnesses.saveHarness}
        </button>
      </div>
      {probeStatus !== '' && (
        <p role="status" className="muted-block">
          {probeStatus}
        </p>
      )}
    </form>
  )
}
