import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type { FusionProfile, Harness, LocalSettings, TierMode } from './api'
import { errorMessage, requireData, requireSuccess } from './api'

type Props = {
  harnesses: Harness[]
  settings: LocalSettings
  profiles: FusionProfile[]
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
  profiles,
  initialTab = 'tiers',
  onSaved,
  onClose,
  onStartSession,
}: Props) {
  const api = window.acpcLocal
  const fallback = harnesses[0]?.id ?? ''
  const [tab, setTab] = useState<'tiers' | 'models'>(initialTab)
  const [tierMode, setTierMode] = useState<TierMode>(settings.tier_mode)
  const [leadHarness, setLeadHarness] = useState(settings.lead_harness ?? fallback)
  const [leadModel, setLeadModel] = useState(settings.lead_model ?? '')
  const [middleHarness, setMiddleHarness] = useState(settings.middle_harness ?? fallback)
  const [middleModel, setMiddleModel] = useState(settings.middle_model ?? '')
  const [workerHarness, setWorkerHarness] = useState(settings.worker_harness ?? fallback)
  const [workerModel, setWorkerModel] = useState(settings.worker_model ?? '')
  const [allowWorkers, setAllowWorkers] = useState(settings.allow_automated_workers)
  const [harnessDraftModels, setHarnessDraftModels] = useState<Record<string, string>>({})
  const [profileName, setProfileName] = useState('')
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
    setLeadHarness(valid(settings.lead_harness))
    setLeadModel(settings.lead_model ?? '')
    setMiddleHarness((prev) => valid(settings.middle_harness ?? prev))
    setMiddleModel(settings.middle_model ?? '')
    setWorkerHarness((prev) => valid(settings.worker_harness ?? prev))
    setWorkerModel(settings.worker_model ?? '')
    setAllowWorkers(settings.allow_automated_workers)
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
    if (tierMode !== 'solo' && !allowWorkers) {
      setStatus('Authorize automated downstream workers before enabling 2-tier or 3-tier Fusion.')
      return
    }
    setBusyAction('save-tiers')
    try {
      const next: LocalSettings = {
        ...settings,
        tier_mode: tierMode,
        lead_harness: emptyToNull(leadHarness),
        lead_model: emptyToNull(leadModel),
        middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
        middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
        worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
        worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        allow_automated_workers: allowWorkers,
      }
      requireSuccess(await api.saveSettings(next))
      await onSaved()
      setStatus('Saved Fusion tier settings to shared Turso DB.')
    } catch (error) {
      setStatus(errorMessage(error, 'Could not save Fusion settings.'))
    } finally {
      setBusyAction(null)
    }
  }

  const saveAsProfile = async () => {
    if (api === undefined || busy || profileName.trim() === '' || leadHarness === '') return
    setBusyAction('save-profile')
    try {
      const name = profileName.trim()
      requireSuccess(
        await api.saveProfile(name, {
          name,
          tier_mode: tierMode,
          lead_harness: leadHarness,
          lead_model: emptyToNull(leadModel),
          middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
          middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
          worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
          worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        }),
      )
      setProfileName('')
      await onSaved()
      setStatus(`Saved profile "${name}".`)
    } catch (error) {
      setStatus(errorMessage(error, 'Could not save profile.'))
    } finally {
      setBusyAction(null)
    }
  }

  const loadProfile = (profile: FusionProfile) => {
    setTierMode(profile.tier_mode)
    setLeadHarness(profile.lead_harness)
    setLeadModel(profile.lead_model ?? '')
    if (profile.middle_harness) setMiddleHarness(profile.middle_harness)
    setMiddleModel(profile.middle_model ?? '')
    if (profile.worker_harness) setWorkerHarness(profile.worker_harness)
    setWorkerModel(profile.worker_model ?? '')
    if (profile.tier_mode !== 'solo') setAllowWorkers(true)
    setStatus(`Loaded profile "${profile.name}". Click Save Fusion defaults to apply.`)
  }

  const deleteProfile = async (name: string) => {
    if (api === undefined || busy) return
    setBusyAction(`delete-profile:${name}`)
    try {
      requireSuccess(await api.deleteProfile(name))
      await onSaved()
      setStatus(`Removed profile "${name}".`)
    } catch (error) {
      setStatus(errorMessage(error, 'Could not delete profile.'))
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
    <section className="create-panel" aria-label="Fusion and Model Configuration">
      <div className="panel-header-row">
        <div className="secret-tools">
          <button
            type="button"
            className={tab === 'tiers' ? undefined : 'quiet-button'}
            onClick={() => setTab('tiers')}
          >
            Step 2 · Tiers &amp; Fusion
          </button>
          <button
            type="button"
            className={tab === 'models' ? undefined : 'quiet-button'}
            onClick={() => setTab('models')}
          >
            Step 3 · Per-Harness Models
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
                  ? '1-tier Solo'
                  : mode === 'two_tier'
                    ? '2-tier Fusion'
                    : '3-tier Fusion'}
              </button>
            ))}
          </div>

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
              <label>
                <input
                  type="checkbox"
                  checked={allowWorkers}
                  onChange={(e) => setAllowWorkers(e.currentTarget.checked)}
                />{' '}
                Authorize automated downstream workers
              </label>
              {consumerFlagged.length > 0 && (
                <p className="catalog-notice" role="status">
                  Warning: [{consumerFlagged.join(', ')}] marked consumer_subscription; verify
                  provider Terms of Service before automated delegation.
                </p>
              )}
            </>
          )}

          <button type="submit" disabled={busy}>
            {busyAction === 'save-tiers' ? 'Saving...' : 'Save Fusion defaults'}
          </button>

          <div className="panel-header-row">
            <input
              aria-label="Profile name"
              value={profileName}
              placeholder="Save preset as..."
              onChange={(e) => setProfileName(e.currentTarget.value)}
            />
            <button
              type="button"
              className="quiet-button"
              disabled={busy || profileName.trim() === ''}
              onClick={() => void saveAsProfile()}
            >
              Save profile
            </button>
          </div>
          {profiles.length > 0 && (
            <ul className="nav-list">
              {profiles.map((prof) => (
                <li key={prof.name} className="panel-header-row">
                  <button
                    type="button"
                    className="quiet-button"
                    onClick={() => loadProfile(prof)}
                  >
                    {prof.name} (
                    {prof.tier_mode === 'solo'
                      ? '1-tier'
                      : prof.tier_mode === 'two_tier'
                        ? '2-tier'
                        : '3-tier'}
                    )
                  </button>
                  <button
                    type="button"
                    className="quiet-button"
                    disabled={busy}
                    onClick={() => void deleteProfile(prof.name)}
                  >
                    Delete
                  </button>
                </li>
              ))}
            </ul>
          )}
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
