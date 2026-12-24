import { useCallback, useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type {
  DelegationPolicy,
  Harness,
  LocalSettings,
  TierMode,
  TierPreferencesInput,
  TierTarget,
} from './api'
import { errorMessage, requireData, requireSuccess } from './api'
import { STRINGS } from '../strings'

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
  const [delegationTimeoutSecs, setDelegationTimeoutSecs] = useState(String(settings.delegation_timeout_secs ?? 600))
  const [includeSessionBrief, setIncludeSessionBrief] = useState(settings.delegation_include_session_brief ?? true)
  const [leadHarness, setLeadHarness] = useState(settings.lead_harness ?? fallback)
  const [leadModel, setLeadModel] = useState(settings.lead_model ?? '')
  const [leadEffort, setLeadEffort] = useState('')
  const [middleHarness, setMiddleHarness] = useState(settings.middle_harness ?? fallback)
  const [middleModel, setMiddleModel] = useState(settings.middle_model ?? '')
  const [middleEffort, setMiddleEffort] = useState('')
  const [workerHarness, setWorkerHarness] = useState(settings.worker_harness ?? fallback)
  const [workerModel, setWorkerModel] = useState(settings.worker_model ?? '')
  const [workerEffort, setWorkerEffort] = useState('')
  const [tierTargets, setTierTargets] = useState<TierTarget[]>([])
  const [harnessDraftModels, setHarnessDraftModels] = useState<Record<string, string>>({})
  const [status, setStatus] = useState('')
  const [busyAction, setBusyAction] = useState<string | null>(null)

  const busy = busyAction !== null

  const loadTierTargets = useCallback(async (): Promise<TierTarget[]> => {
    if (api === undefined) return []
    try {
      return requireData(requireSuccess(await api.tierTargets())).targets
    } catch {
      return []
    }
  }, [api])

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab])

  useEffect(() => {
    let cancelled = false
    void loadTierTargets().then((targets) => {
      if (!cancelled) setTierTargets(targets)
    })
    return () => {
      cancelled = true
    }
  }, [loadTierTargets])

  useEffect(() => {
    const savedEffort = (tier: TierTarget['tier']) =>
      tierTargets.find((target) => target.tier === tier)?.effort ?? ''
    setLeadEffort(savedEffort('lead'))
    setMiddleEffort(savedEffort('middle'))
    setWorkerEffort(savedEffort('worker'))
  }, [tierTargets])

  useEffect(() => {
    const valid = (id: string | null) =>
      id && harnesses.some((h) => h.id === id) ? id : fallback
    setTierMode(settings.tier_mode)
    setDelegationPolicy(settings.delegation_policy ?? 'flexible')
    setDelegationTimeoutSecs(String(settings.delegation_timeout_secs ?? 600))
    setIncludeSessionBrief(settings.delegation_include_session_brief ?? true)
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
    return def ? STRINGS.settings.fusion.inherits(def) : STRINGS.settings.fusion.agentDefault
  }
  const effortOptionsFor = (harnessId: string, modelId: string) => {
    const harness = harnessById(harnessId)
    const explicit = modelId.trim()
    const effectiveModel = explicit !== '' ? explicit : (harness?.default_model ?? '')
    const modelOptions =
      effectiveModel !== '' ? harness?.model_effort_options?.[effectiveModel] : undefined
    return modelOptions !== undefined && modelOptions.length > 0
      ? modelOptions
      : (harness?.effort_options ?? [])
  }
  const changeLeadHarness = (value: string) => {
    setLeadHarness(value)
    setLeadModel('')
    setLeadEffort('')
  }
  const changeMiddleHarness = (value: string) => {
    setMiddleHarness(value)
    setMiddleModel('')
    setMiddleEffort('')
  }
  const changeWorkerHarness = (value: string) => {
    setWorkerHarness(value)
    setWorkerModel('')
    setWorkerEffort('')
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
    setStatus(STRINGS.settings.fusion.probingModels(item.id))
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
        setStatus(STRINGS.settings.fusion.discoveredModels(reply.models?.length ?? 0, item.id))
      } else {
        setStatus(STRINGS.settings.fusion.probeFailedWithError(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.fusion.probeFailed(item.id)))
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
      setStatus(STRINGS.settings.fusion.defaultModelSaved(item.id, nextModel ?? STRINGS.settings.fusion.agentDefault))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.fusion.updateModelFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveTierPreference = async (
    tier: TierPreferencesInput['tier'],
    harnessId: string,
    model: string,
    effort: string,
  ) => {
    if (api === undefined || harnessId.trim() === '') return
    const modelId = emptyToNull(model)
    const thoughtLevel = emptyToNull(effort)
    const target = tierTargets.find(
      (candidate) => candidate.tier === tier && candidate.harness_id === harnessId,
    )
    const hasSavedValues =
      target !== undefined &&
      ((target.model_id ?? null) !== null || (target.effort ?? null) !== null)
    if (modelId === null && thoughtLevel === null && !hasSavedValues) return
    const body: TierPreferencesInput = {
      tier,
      harness_id: harnessId,
    }
    if (target?.revision !== undefined) body.expected_revision = target.revision
    if (modelId !== null) body.model_id = modelId
    if (thoughtLevel !== null) {
      body.thought_level = thoughtLevel
    } else if ((target?.effort ?? null) !== null) {
      body.thought_level = ''
    }
    requireSuccess(await api.setTierPreferences(body))
  }

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    setBusyAction('save-tiers')
    try {
      const parsedTimeout = Number.parseInt(delegationTimeoutSecs, 10)
      const next: LocalSettings = {
        ...settings,
        tier_mode: tierMode,
        delegation_policy: delegationPolicy,
        delegation_timeout_secs: Number.isFinite(parsedTimeout) ? Math.min(Math.max(parsedTimeout, 1), 86400) : 600,
        delegation_include_session_brief: includeSessionBrief,
        lead_harness: emptyToNull(leadHarness),
        lead_model: emptyToNull(leadModel),
        middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
        middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
        worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
        worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        allow_automated_workers: tierMode !== 'solo',
      }
      requireSuccess(await api.saveSettings(next))
      await saveTierPreference('lead', leadHarness, leadModel, leadEffort)
      if (tierMode === 'three_tier') {
        await saveTierPreference('middle', middleHarness, middleModel, middleEffort)
      }
      if (tierMode !== 'solo') {
        await saveTierPreference('worker', workerHarness, workerModel, workerEffort)
      }
      const targets = await loadTierTargets()
      setTierTargets(targets)
      await onSaved()
      setStatus(STRINGS.settings.fusion.savedTierSettings)
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.saveTierSettings))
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
          {STRINGS.settings.fusion.tierModelLabel(label, harnessId)}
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
                {m.name !== m.id ? STRINGS.settings.fusion.modelDisplayName(m.name, m.id) : m.id}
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
              {busyAction === `probe:${h.id}` ? STRINGS.settings.fusion.probing : STRINGS.settings.fusion.probeButton(models.length)}
            </button>
          )}
        </div>
      </>
    )
  }

  const renderEffortInput = (
    inputId: string,
    label: string,
    harnessId: string,
    modelId: string,
    value: string,
    onChange: (val: string) => void,
  ) => {
    const options = effortOptionsFor(harnessId, modelId).filter(
      (option) => option.value.trim() !== '',
    )
    const hasCurrent = value !== '' && options.some((option) => option.value === value)
    return (
      <>
        <label htmlFor={inputId}>
          {STRINGS.settings.fusion.tierEffortLabel(label, harnessId)}
        </label>
        <div className="model-field-row">
          <select
            id={inputId}
            value={value}
            disabled={busy || (options.length === 0 && value === '')}
            onChange={(e) => onChange(e.currentTarget.value)}
          >
            <option value="">{STRINGS.settings.fusion.defaultEffort}</option>
            {value !== '' && !hasCurrent && <option value={value}>{value}</option>}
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

  return (
    <section className="create-panel" aria-label={STRINGS.settings.fusion.ariaLabel}>
      <div className="panel-header-row">
        <div className="secret-tools">
          <button
            type="button"
            className={tab === 'tiers' ? undefined : 'quiet-button'}
            onClick={() => setTab('tiers')}
          >
            {STRINGS.settings.fusion.stepTiers}
          </button>
          <button
            type="button"
            className={tab === 'models' ? undefined : 'quiet-button'}
            onClick={() => setTab('models')}
          >
            {STRINGS.settings.fusion.stepModels}
          </button>
        </div>
        <div className="secret-tools">
          {onStartSession && harnesses.length > 0 && (
            <button type="button" disabled={busy} onClick={onStartSession}>
              {STRINGS.works.localWorkspace.startSession}
            </button>
          )}
          <button type="button" className="quiet-button" onClick={onClose}>
            {STRINGS.common.actions.close}
          </button>
        </div>
      </div>

      {harnesses.length === 0 ? (
        <p className="muted-block">{STRINGS.settings.fusion.configureHarnessFirst}</p>
      ) : tab === 'models' ? (
        <div className="nav-group">
          <p className="muted-block">
            {STRINGS.settings.fusion.defaultsIntro}
          </p>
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
                    value={harnessDraftModels[item.id] ?? ''}
                    placeholder={
                      models.length > 0
                        ? STRINGS.settings.fusion.cachedModelsPlaceholder(models.length)
                        : STRINGS.settings.fusion.agentDefault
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
                        {m.name !== m.id ? STRINGS.settings.fusion.modelDisplayName(m.name, m.id) : m.id}
                      </option>
                    ))}
                  </datalist>
                  <button
                    type="button"
                    className="quiet-button"
                    disabled={busy}
                    onClick={() => void probeHarnessModels(item)}
                  >
                    {busyAction === `probe:${item.id}` ? STRINGS.settings.fusion.probing : STRINGS.settings.fusion.probeButton(models.length)}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void saveHarnessDefaultModel(item)}
                  >
                    {busyAction === `model:${item.id}` ? STRINGS.settings.fusion.saving : STRINGS.common.actions.save}
                  </button>
                </li>
              )
            })}
          </ul>
        </div>
      ) : (
        <form className="create-form" onSubmit={(event) => void save(event)}>
          <div className="secret-tools" role="group" aria-label={STRINGS.settings.fusion.tierMode}>
            {(['solo', 'two_tier', 'three_tier'] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                className={tierMode === mode ? undefined : 'quiet-button'}
                onClick={() => setTierMode(mode)}
              >
                {mode === 'solo'
                  ? STRINGS.common.tiers.solo
                  : mode === 'two_tier'
                    ? STRINGS.common.tiers.two
                    : STRINGS.common.tiers.three}
              </button>
            ))}
          </div>

          <div className="delegation-policy-field" role="group" aria-label={STRINGS.settings.fusion.delegationPolicy}>
            <span className="effort-label">{STRINGS.settings.fusion.delegationPolicy}</span>
            <button
              type="button"
              className={delegationPolicy === 'flexible' ? undefined : 'quiet-button'}
              aria-pressed={delegationPolicy === 'flexible'}
              onClick={() => setDelegationPolicy('flexible')}
            >
              {STRINGS.settings.fusion.flexible}
            </button>
            <button
              type="button"
              className={delegationPolicy === 'coordinator' ? undefined : 'quiet-button'}
              aria-pressed={delegationPolicy === 'coordinator'}
              onClick={() => setDelegationPolicy('coordinator')}
            >
              {STRINGS.settings.fusion.coordinator}
            </button>
          </div>
          <p className="muted-block">
            {STRINGS.settings.fusion.delegationDescription}
          </p>

          <label htmlFor="fusion-delegation-timeout">{STRINGS.settings.fusion.delegationTimeout}</label>
          <input
            id="fusion-delegation-timeout"
            type="number"
            min="1"
            max="86400"
            value={delegationTimeoutSecs}
            onChange={(e) => setDelegationTimeoutSecs(e.currentTarget.value)}
          />
          <p className="muted-block">
            {STRINGS.settings.fusion.delegationTimeoutDescription}
          </p>

          <label>
            <input
              type="checkbox"
              checked={includeSessionBrief}
              onChange={(e) => setIncludeSessionBrief(e.currentTarget.checked)}
            />{' '}
            {STRINGS.settings.fusion.sessionBrief}
          </label>
          <p className="muted-block">
            {STRINGS.settings.fusion.sessionBriefDescription}
          </p>
          <label htmlFor="fusion-lead">{STRINGS.settings.fusion.leadHarness}</label>
          <select
            id="fusion-lead"
            value={leadHarness}
            onChange={(e) => changeLeadHarness(e.currentTarget.value)}
          >
            {harnesses.map((h) => (
              <option key={h.id} value={h.id}>
                {h.id}
              </option>
            ))}
          </select>
          {renderModelInput('fusion-lead-model', STRINGS.settings.fusion.leadModelOverride, leadHarness, leadModel, setLeadModel)}
          {renderEffortInput(
            'fusion-lead-effort',
            STRINGS.settings.fusion.leadEffort,
            leadHarness,
            leadModel,
            leadEffort,
            setLeadEffort,
          )}

          {tierMode === 'three_tier' && (
            <>
              <label htmlFor="fusion-middle">{STRINGS.settings.fusion.middleHarness}</label>
              <select
                id="fusion-middle"
                value={middleHarness}
                onChange={(e) => changeMiddleHarness(e.currentTarget.value)}
              >
                {harnesses.map((h) => (
                  <option key={h.id} value={h.id}>
                    {h.id}
                  </option>
                ))}
              </select>
              {renderModelInput(
                'fusion-middle-model',
                STRINGS.settings.fusion.middleModelOverride,
                middleHarness,
                middleModel,
                setMiddleModel,
              )}
              {renderEffortInput(
                'fusion-middle-effort',
                STRINGS.settings.fusion.middleEffort,
                middleHarness,
                middleModel,
                middleEffort,
                setMiddleEffort,
              )}
            </>
          )}

          {tierMode !== 'solo' && (
            <>
              <label htmlFor="fusion-worker">{STRINGS.settings.fusion.workerHarness}</label>
              <select
                id="fusion-worker"
                value={workerHarness}
                onChange={(e) => changeWorkerHarness(e.currentTarget.value)}
              >
                {harnesses.map((h) => (
                  <option key={h.id} value={h.id}>
                    {h.id}
                  </option>
                ))}
              </select>
              {renderModelInput(
                'fusion-worker-model',
                STRINGS.settings.fusion.workerModelOverride,
                workerHarness,
                workerModel,
                setWorkerModel,
              )}
              {renderEffortInput(
                'fusion-worker-effort',
                STRINGS.settings.fusion.workerEffort,
                workerHarness,
                workerModel,
                workerEffort,
                setWorkerEffort,
              )}
              {consumerFlagged.length > 0 && (
                <p className="catalog-notice" role="status">
                  {STRINGS.settings.fusion.consumerSubscriptionNote(consumerFlagged.join(', '))}
                </p>
              )}
            </>
          )}

          <button type="submit" disabled={busy}>
            {busyAction === 'save-tiers' ? STRINGS.settings.fusion.saving : STRINGS.common.actions.save}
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
