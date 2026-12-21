import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type { Harness, DelegationPolicy, LocalSettings, TierMode } from './api'
import { errorMessage, requireData, requireSuccess } from './api'

type Props = {
  harnesses: Harness[]
  settings: LocalSettings
  initialTab?: 'tiers' | 'models'
  onSaved: () => Promise<void>
  onClose: () => void
  onStartSession?: () => void
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim()
  return trimmed === '' ? null : trimmed
}

export function FusionPanel({
  harnesses,
  settings,
  initialTab = 'tiers',
  onSaved,
  onClose,
  onStartSession,
}: Props) {
  const api = window.acpcLocal
  const fallback = harnesses[0]?.id ?? ''
  const [tab, setTab] = useState<'tiers' | 'models'>(initialTab)
  const [tierMode, setTierMode] = useState<TierMode>(settings.tier_mode)
  const [delegationPolicy, setDelegationPolicy] = useState<DelegationPolicy>(settings.delegation_policy ?? 'flexible')
  const [leadHarness, setLeadHarness] = useState(settings.lead_harness ?? fallback)
  const [leadModel, setLeadModel] = useState(settings.lead_model ?? '')
  const [middleHarness, setMiddleHarness] = useState(settings.middle_harness ?? fallback)
  const [middleModel, setMiddleModel] = useState(settings.middle_model ?? '')
  const [workerHarness, setWorkerHarness] = useState(settings.worker_harness ?? fallback)
  const [workerModel, setWorkerModel] = useState(settings.worker_model ?? '')
  const [harnessDraftModels, setHarnessDraftModels] = useState<Record<string, string>>({})
  const [status, setStatus] = useState('')
  const [busyAction, setBusyAction] = useState<string | null>(null)

  const busy = busyAction !== null

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab])

  useEffect(() => {
    const valid = (id: string | null) =>
      id && harnesses.some((h) => h.id === id) ? id : fallback
    setTierMode(settings.tier_mode)
    setDelegationPolicy(settings.delegation_policy ?? 'flexible')
    setLeadHarness(valid(settings.lead_harness))
    setLeadModel(settings.lead_model ?? '')
    setMiddleHarness((prev) => valid(settings.middle_harness ?? prev))
    setMiddleModel(settings.middle_model ?? '')
    setWorkerHarness((prev) => valid(settings.worker_harness ?? prev))
    setWorkerModel(settings.worker_model ?? '')
  }, [settings, harnesses, fallback])

  useEffect(() => {
    const drafts: Record<string, string> = {}
    for (const h of harnesses) {
      drafts[h.id] = h.default_model ?? ''
    }
    setHarnessDraftModels(drafts)
  }, [harnesses])

  const harnessById = (id: string) => harnesses.find((h) => h.id === id)
  const inheritedPlaceholder = (id: string) => {
    const def = harnessById(id)?.default_model
    return def ? `↳ inherits ${def}` : 'agent default'
  }

  const consumerFlagged = harnesses
    .filter(
      (h) =>
        h.consumer_subscription &&
        ((tierMode === 'three_tier' && h.id === middleHarness) ||
          (tierMode !== 'solo' && h.id === workerHarness)),
    )
    .map((h) => h.id)

  const probeHarnessModels = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(`Probing models for "${item.id}"...`)
    try {
      const reply = requireData(
        requireSuccess(
          await api.probeHarness(
            {
              command: item.command,
              args: item.args,
              env: item.env,
              login: item.login,
              consumer_subscription: item.consumer_subscription,
              default_model: item.default_model,
            },
            item.id,
          ),
        ),
      )
      if (reply.ok) {
        await onSaved()
        setStatus(`Discovered ${reply.models?.length ?? 0} model(s) for "${item.id}".`)
      } else {
        setStatus(`Probe "${item.id}" failed: ${reply.error}`)
      }
    } catch (error) {
      setStatus(errorMessage(error, `Probe "${item.id}" failed.`))
    } finally {
      setBusyAction(null)
    }
  }

  const saveHarnessDefaultModel = async (item: Harness) => {
    if (api === undefined || busy) return
    const nextModel = emptyToNull(harnessDraftModels[item.id] ?? '')
    setBusyAction(`model:${item.id}`)
    try {
      requireSuccess(
        await api.saveHarness(item.id, {
          command: item.command,
          args: item.args,
          env: item.env,
          login: item.login,
          consumer_subscription: item.consumer_subscription,
          default_model: nextModel,
        }),
      )
      await onSaved()
      setStatus(`Default model for "${item.id}" set to ${nextModel ?? 'agent default'}.`)
    } catch (error) {
      setStatus(errorMessage(error, `Could not update model for "${item.id}".`))
    } finally {
      setBusyAction(null)
    }
  }

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    setBusyAction('save-tiers')
    try {
      const next: LocalSettings = {
        ...settings,
        tier_mode: tierMode,
        delegation_policy: delegationPolicy,
        lead_harness: emptyToNull(leadHarness),
        lead_model: emptyToNull(leadModel),
        middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
        middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
        worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
        worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        allow_automated_workers: tierMode !== 'solo',
      }
      requireSuccess(await api.saveSettings(next))
      await onSaved()
      setStatus('Saved tier settings.')
    } catch (error) {
      setStatus(errorMessage(error, 'Could not save tier settings.'))
    } finally {
      setBusyAction(null)
    }
  }

  const renderModelInput = (
    inputId: string,
    label: string,
    harnessId: string,
    value: string,
    onChange: (val: string) => void,
  ) => {
    const h = harnessById(harnessId)
    const models = h?.models ?? []
    const listId = `${inputId}-list`
    return (
      <>
        <label htmlFor={inputId}>
          {label} ({harnessId || 'none'})
        </label>
        <div className="model-field-row">
          <input
            id={inputId}
            list={listId}
            value={value}
            placeholder={inheritedPlaceholder(harnessId)}
            onChange={(e) => onChange(e.currentTarget.value)}
          />
          <datalist id={listId}>
            {models.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name !== m.id ? `${m.name} (${m.id})` : m.id}
              </option>
            ))}
          </datalist>
          {h && (
            <button
              type="button"
              className="quiet-button"
              disabled={busy}
              onClick={() => void probeHarnessModels(h)}
            >
              {busyAction === `probe:${h.id}` ? 'Probing...' : `Probe (${models.length})`}
            </button>
          )}
        </div>
      </>
    )
  }

  return (
    <section className="create-panel" aria-label="Tiers and Model Configuration">
      <div className="panel-header-row">
        <div className="secret-tools">
          <button
            type="button"
            className={tab === 'tiers' ? undefined : 'quiet-button'}
            onClick={() => setTab('tiers')}
          >
            Step 2 · Tiers
          </button>
          <button
            type="button"
            className={tab === 'models' ? undefined : 'quiet-button'}
            onClick={() => setTab('models')}
          >
            Step 3 · Models
          </button>
        </div>
        <div className="secret-tools">
          {onStartSession && harnesses.length > 0 && (
            <button type="button" disabled={busy} onClick={onStartSession}>
              ▶ Start Session
            </button>
          )}
          <button type="button" className="quiet-button" onClick={onClose}>
            Close
          </button>
        </div>
      </div>

      {harnesses.length === 0 ? (
        <p className="muted-block">Configure at least one local harness in Step 1 first.</p>
      ) : tab === 'models' ? (
        <div className="nav-group">
          <p className="muted-block">
            Set a default model for each configured harness. Tier overrides below inherit these defaults when blank.
          </p>
          <ul className="nav-list">
            {harnesses.map((item) => {
              const listId = `harness-default-models-${item.id}`
              const models = item.models ?? []
              return (
                <li key={item.id} className="model-field-row">
                  <strong>{item.id}</strong>
                  <input
                    aria-label={`Default model for ${item.id}`}
                    list={listId}
                    value={harnessDraftModels[item.id] ?? ''}
                    placeholder={
                      models.length > 0
                        ? `Choose from ${models.length} cached model(s)...`
                        : 'agent default'
                    }
                    onChange={(e) =>
                      setHarnessDraftModels((prev) => ({
                        ...prev,
                        [item.id]: e.currentTarget.value,
                      }))
                    }
                  />
                  <datalist id={listId}>
                    {models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.name !== m.id ? `${m.name} (${m.id})` : m.id}
                      </option>
                    ))}
                  </datalist>
                  <button
                    type="button"
                    className="quiet-button"
                    disabled={busy}
                    onClick={() => void probeHarnessModels(item)}
                  >
                    {busyAction === `probe:${item.id}` ? 'Probing...' : `Probe (${models.length})`}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void saveHarnessDefaultModel(item)}
                  >
                    {busyAction === `model:${item.id}` ? 'Saving...' : 'Save'}
                  </button>
                </li>
              )
            })}
          </ul>
        </div>
      ) : (
        <form className="create-form" onSubmit={(event) => void save(event)}>
          <div className="secret-tools" role="group" aria-label="Tier mode">
            {(['solo', 'two_tier', 'three_tier'] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                className={tierMode === mode ? undefined : 'quiet-button'}
                onClick={() => setTierMode(mode)}
              >
                {mode === 'solo'
                  ? '1-tier'
                  : mode === 'two_tier'
                    ? '2-tier'
                    : '3-tier'}
              </button>
            ))}
          </div>

          <div className="delegation-policy-field" role="group" aria-label="Delegation policy">
            <span className="effort-label">Delegation policy</span>
            <button
              type="button"
              className={delegationPolicy === 'flexible' ? undefined : 'quiet-button'}
              aria-pressed={delegationPolicy === 'flexible'}
              onClick={() => setDelegationPolicy('flexible')}
            >
              Flexible
            </button>
            <button
              type="button"
              className={delegationPolicy === 'coordinator' ? undefined : 'quiet-button'}
              aria-pressed={delegationPolicy === 'coordinator'}
              onClick={() => setDelegationPolicy('coordinator')}
            >
              Coordinator
            </button>
          </div>
          <p className="muted-block">
            Flexible lets the lead implement directly when that is simpler and delegate otherwise. Coordinator keeps mutating implementation work with workers while the lead owns review and final answers.
          </p>

          <label htmlFor="fusion-lead">Lead harness</label>
          <select
            id="fusion-lead"
            value={leadHarness}
            onChange={(e) => setLeadHarness(e.currentTarget.value)}
          >
            {harnesses.map((h) => (
              <option key={h.id} value={h.id}>
                {h.id}
              </option>
            ))}
          </select>
          {renderModelInput('fusion-lead-model', 'Lead model override', leadHarness, leadModel, setLeadModel)}

          {tierMode === 'three_tier' && (
            <>
              <label htmlFor="fusion-middle">Middle harness</label>
              <select
                id="fusion-middle"
                value={middleHarness}
                onChange={(e) => setMiddleHarness(e.currentTarget.value)}
              >
                {harnesses.map((h) => (
                  <option key={h.id} value={h.id}>
                    {h.id}
                  </option>
                ))}
              </select>
              {renderModelInput(
                'fusion-middle-model',
                'Middle model override',
                middleHarness,
                middleModel,
                setMiddleModel,
              )}
            </>
          )}

          {tierMode !== 'solo' && (
            <>
              <label htmlFor="fusion-worker">Worker harness</label>
              <select
                id="fusion-worker"
                value={workerHarness}
                onChange={(e) => setWorkerHarness(e.currentTarget.value)}
              >
                {harnesses.map((h) => (
                  <option key={h.id} value={h.id}>
                    {h.id}
                  </option>
                ))}
              </select>
              {renderModelInput(
                'fusion-worker-model',
                'Worker model override',
                workerHarness,
                workerModel,
                setWorkerModel,
              )}
              {consumerFlagged.length > 0 && (
                <p className="catalog-notice" role="status">
                  Note: [{consumerFlagged.join(', ')}] marked consumer-subscription; check provider
                  Terms of Service for automated workers.
                </p>
              )}
            </>
          )}

          <button type="submit" disabled={busy}>
            {busyAction === 'save-tiers' ? 'Saving...' : 'Save'}
          </button>
        </form>
      )}
      {status !== '' && (
        <p role="status" className="muted-block">
          {status}
        </p>
      )}
    </section>
  )
}
