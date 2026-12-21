import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type {
  Harness,
  HarnessInput,
  RegistryAgentCandidate,
  RegistryCatalogSnapshot,
  SessionModel,
} from './api'
import { errorMessage, requireData, requireSuccess } from './api'
import {
  buildHarnessFromForm,
  deriveHarnessId,
  formatCommandLine,
} from './harnessFormHelpers'
import { STRINGS } from '../strings'

type Props = {
  harnesses: Harness[]
  onChanged: () => Promise<void>
  onClose: () => void
  onNextStep?: () => void
  onStartSession?: () => void
}

type PendingConsent = {
  id: string
  name: string
  runner: string
  packageName: string
  command: string
  args: string[]
  runnerAvailable: boolean
}

export function HarnessesPanel({
  harnesses,
  onChanged,
  onClose,
  onNextStep,
  onStartSession,
}: Props) {
  const api = window.acpcLocal
  const [catalog, setCatalog] = useState<RegistryCatalogSnapshot>({ synced_at_ms: null, agents: [] })
  const [filter, setFilter] = useState('')
  const [pendingConsent, setPendingConsent] = useState<PendingConsent | null>(null)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [idOverride, setIdOverride] = useState('')
  const [commandLine, setCommandLine] = useState('')
  const [defaultModel, setDefaultModel] = useState('')
  const [probedModels, setProbedModels] = useState<SessionModel[]>([])
  const [envText, setEnvText] = useState('')
  const [loginText, setLoginText] = useState('')
  const [consumerSub, setConsumerSub] = useState(false)
  const [showAdvanced, setShowAdvanced] = useState(false)
  const [probeStatus, setProbeStatus] = useState('')
  const [status, setStatus] = useState('')
  const [busyAction, setBusyAction] = useState<string | null>(null)

  const busy = busyAction !== null

  useEffect(() => {
    if (api === undefined) return
    void api.registryCatalog().then((reply) => {
      if (reply.status === 200 && reply.data !== null) setCatalog(reply.data)
    })
  }, [api])

  const resetForm = () => {
    setEditingId(null)
    setIdOverride('')
    setCommandLine('')
    setDefaultModel('')
    setProbedModels([])
    setEnvText('')
    setLoginText('')
    setConsumerSub(false)
    setShowAdvanced(false)
    setProbeStatus('')
  }

  const loadForEdit = (item: Harness) => {
    setEditingId(item.id)
    setIdOverride(item.id)
    setCommandLine(formatCommandLine(item.command, item.args))
    setDefaultModel(item.default_model ?? '')
    setProbedModels(item.models ?? [])
    setEnvText(
      Object.entries(item.env)
        .map(([k, v]) => `${k}=${v}`)
        .join('\n'),
    )
    setLoginText(item.login ? formatCommandLine(item.login.command, item.login.args) : '')
    setConsumerSub(item.consumer_subscription)
    setShowAdvanced(
      Object.keys(item.env).length > 0 || item.login !== null || item.consumer_subscription,
    )
    setProbeStatus('')
    setStatus(STRINGS.settings.harnesses.editing(item.id))
  }

  const syncOfficialRegistry = async () => {
    if (api === undefined || busy) return
    setBusyAction('sync')
    setStatus(STRINGS.settings.harnesses.syncingRegistry)
    try {
      const reply = requireData(requireSuccess(await api.syncRegistry()))
      setCatalog(reply)
      setStatus(STRINGS.settings.harnesses.syncedRegistry(reply.agents.length))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.reachRegistry))
    } finally {
      setBusyAction(null)
    }
  }

  const saveResolvedAgent = async (agentId: string, cmd: string, args: string[]) => {
    if (api === undefined || busy) return
    setBusyAction(`add:${agentId}`)
    try {
      const payload: HarnessInput = {
        command: cmd,
        args,
        env: {},
        login: null,
        consumer_subscription: false,
        default_model: null,
      }
      requireSuccess(await api.saveHarness(agentId, payload))
      await onChanged()
      setPendingConsent(null)
      setStatus(STRINGS.settings.harnesses.addedAgent(agentId))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.addFailed(agentId)))
    } finally {
      setBusyAction(null)
    }
  }

  const handleRegistryPick = (agent: RegistryAgentCandidate) => {
    const res = agent.resolution
    if (res.kind === 'local_binary') {
      void saveResolvedAgent(agent.id, res.command, res.args)
      return
    }
    if (res.kind === 'package_runner') {
      setPendingConsent({
        id: agent.id,
        name: agent.name,
        runner: res.runner,
        packageName: res.package,
        command: res.command,
        args: res.args,
        runnerAvailable: res.runner_available,
      })
      return
    }
    setEditingId(null)
    setIdOverride(agent.id)
    setCommandLine(formatCommandLine(res.expected_binary ?? '', res.suggested_args))
    setDefaultModel('')
    setProbedModels([])
    setEnvText('')
    setLoginText('')
    setConsumerSub(false)
    setShowAdvanced(true)
    const link = agent.website ?? agent.repository
    setStatus(link ? STRINGS.settings.harnesses.prefilledWithGuide(agent.id, link) : STRINGS.settings.harnesses.prefilled(agent.id))
  }

  const probeConfigured = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(STRINGS.settings.harnesses.probingHarness(item.id))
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
        await onChanged()
        const modelCount = reply.models?.length ?? 0
        setStatus(STRINGS.settings.harnesses.probeConfiguredSuccess(item.id, reply.summary, modelCount))
      } else {
        setStatus(STRINGS.settings.harnesses.probeFailedWithError(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.probeFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  const probeForm = async () => {
    if (api === undefined || busy) return
    const built = buildHarnessFromForm({
      idOverride,
      commandLine,
      defaultModel,
      envText,
      loginText,
      consumerSub,
    })
    if (!built.ok) {
      setProbeStatus(built.error)
      return
    }
    setBusyAction('probe-form')
    setProbeStatus(STRINGS.settings.harnesses.testingHandshake)
    try {
      const targetId = editingId ?? undefined
      const reply = requireData(requireSuccess(await api.probeHarness(built.input, targetId)))
      if (reply.ok) {
        if (reply.resolved_command && reply.resolved_args) {
          setCommandLine(formatCommandLine(reply.resolved_command, reply.resolved_args))
        }
        if (reply.models && reply.models.length > 0) {
          setProbedModels(reply.models)
          if (defaultModel.trim() === '' && reply.current_model) {
            setDefaultModel(reply.current_model)
          }
        }
        if (targetId) await onChanged()
        setProbeStatus(STRINGS.settings.harnesses.probeOk(reply.summary))
      } else {
        setProbeStatus(STRINGS.settings.harnesses.probeStatusFailed(reply.error))
      }
    } catch (error) {
      setProbeStatus(errorMessage(error, STRINGS.settings.harnesses.handshakeFailed))
    } finally {
      setBusyAction(null)
    }
  }

  const removeHarness = async (targetId: string) => {
    if (api === undefined || busy) return
    setBusyAction(`remove:${targetId}`)
    try {
      requireSuccess(await api.deleteHarness(targetId))
      if (editingId === targetId) resetForm()
      await onChanged()
      setStatus(STRINGS.settings.harnesses.removed(targetId))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.removeFailed(targetId)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveForm = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    const built = buildHarnessFromForm({
      idOverride,
      commandLine,
      defaultModel,
      envText,
      loginText,
      consumerSub,
    })
    if (!built.ok) {
      setStatus(built.error)
      return
    }

    setBusyAction('save-form')
    try {
      let inputToSave = built.input
      if (inputToSave.args.length === 0 && probedModels.length === 0) {
        try {
          const probe = await api.probeHarness(inputToSave)
          if (probe.status === 200 && probe.data?.ok && probe.data.resolved_args) {
            inputToSave = {
              ...inputToSave,
              command: probe.data.resolved_command ?? inputToSave.command,
              args: probe.data.resolved_args,
            }
          }
        } catch {
          // keep bare command when unreachable
        }
      }
      requireSuccess(await api.saveHarness(built.id, inputToSave))
      if (editingId !== null && editingId !== built.id) {
        requireSuccess(await api.deleteHarness(editingId))
      }
      await onChanged()
      resetForm()
      setStatus(STRINGS.settings.harnesses.savedHarness(built.id))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.saveHarness))
    } finally {
      setBusyAction(null)
    }
  }

  const query = filter.trim().toLowerCase()
  const registryItems = catalog.agents
    .filter((agent) => !harnesses.some((existing) => existing.id === agent.id))
    .filter(
      (agent) =>
        query === '' ||
        agent.id.toLowerCase().includes(query) ||
        agent.name.toLowerCase().includes(query) ||
        agent.description.toLowerCase().includes(query),
    )

  const derivedId = idOverride.trim() || deriveHarnessId(commandLine)
  const formModelOptions =
    probedModels.length > 0
      ? probedModels
      : harnesses.find((h) => h.id === editingId)?.models ?? []

  return (
    <section className="create-panel" aria-label={STRINGS.settings.harnesses.ariaLabel}>
      <div className="panel-header-row">
        <strong>{STRINGS.settings.harnesses.step}</strong>
        <div className="secret-tools">
          {onNextStep && harnesses.length > 0 && (
            <button type="button" className="quiet-button" onClick={onNextStep}>
              {STRINGS.settings.harnesses.nextTiersModels}
            </button>
          )}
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

      {harnesses.length > 0 && (
        <ul className="nav-list">
          {harnesses.map((item) => (
            <li key={item.id} className="panel-header-row">
              <span>
                <strong>{item.id}</strong>{' '}
                <code>{formatCommandLine(item.command, item.args)}</code>{' '}
                <span className="badge-inline">
                  {item.default_model ? STRINGS.settings.harnesses.modelBadge(item.default_model) : STRINGS.settings.harnesses.agentDefault}
                </span>
                {item.models && item.models.length > 0 && (
                  <span className="muted-inline">{STRINGS.settings.harnesses.modelCountSuffix(item.models.length)}</span>
                )}
                {item.consumer_subscription && <span className="muted-inline">{STRINGS.settings.harnesses.consumerSub}</span>}
              </span>
              <span className="secret-tools">
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => void probeConfigured(item)}
                >
                  {busyAction === `probe:${item.id}` ? STRINGS.settings.harnesses.probing : STRINGS.settings.harnesses.testProbe}
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => loadForEdit(item)}
                >
                  {STRINGS.common.actions.edit}
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => void removeHarness(item.id)}
                >
                  {STRINGS.common.actions.remove}
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}

      <form className="create-form" onSubmit={(event) => void saveForm(event)}>
        <div className="panel-header-row">
          <strong>{editingId ? STRINGS.settings.harnesses.editHarnessTitle(editingId) : STRINGS.settings.harnesses.addCustom}</strong>
          {editingId && (
            <button type="button" className="quiet-button" disabled={busy} onClick={resetForm}>
              {STRINGS.settings.harnesses.cancelEdit}
            </button>
          )}
        </div>
        <label htmlFor="harness-cmd">
          {STRINGS.settings.harnesses.command} {derivedId !== '' && <span className="muted-inline">{STRINGS.settings.harnesses.derivedId(derivedId)}</span>}
        </label>
        <input
          id="harness-cmd"
          value={commandLine}
          placeholder={STRINGS.settings.harnesses.commandPlaceholder}
          onChange={(e) => setCommandLine(e.currentTarget.value)}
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
            onChange={(e) => setDefaultModel(e.currentTarget.value)}
          />
          <datalist id="harness-form-models">
            {formModelOptions.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name !== m.id ? STRINGS.settings.fusion.modelDisplayName(m.name, m.id) : m.id}
              </option>
            ))}
          </datalist>
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void probeForm()}>
            {busyAction === 'probe-form' ? STRINGS.settings.harnesses.probing : STRINGS.settings.harnesses.testDiscover}
          </button>
        </div>

        <details
          className="advanced-details"
          open={showAdvanced}
          onToggle={(e) => setShowAdvanced(e.currentTarget.open)}
        >
          <summary>{STRINGS.settings.harnesses.advancedOptions}</summary>
          <div className="create-form">
            <label htmlFor="harness-id">{STRINGS.settings.harnesses.harnessIdOverride}</label>
            <input
              id="harness-id"
              value={idOverride}
              placeholder={derivedId || STRINGS.settings.harnesses.harnessIdPlaceholder}
              onChange={(e) => setIdOverride(e.currentTarget.value)}
            />
            <label htmlFor="harness-env">
              {STRINGS.settings.harnesses.environmentLabel}
            </label>
            <textarea
              id="harness-env"
              rows={2}
              value={envText}
              placeholder={STRINGS.settings.harnesses.environmentPlaceholder}
              onChange={(e) => setEnvText(e.currentTarget.value)}
            />
            <label htmlFor="harness-login">{STRINGS.settings.harnesses.loginCommand}</label>
            <input
              id="harness-login"
              value={loginText}
              placeholder={STRINGS.settings.harnesses.loginCommandPlaceholder}
              onChange={(e) => setLoginText(e.currentTarget.value)}
            />
            <label>
              <input
                type="checkbox"
                checked={consumerSub}
                onChange={(e) => setConsumerSub(e.currentTarget.checked)}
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

      <div className="nav-group">
        <div className="panel-header-row">
          <span className="muted-block">
            {catalog.synced_at_ms !== null
              ? STRINGS.settings.harnesses.registrySummarySynced(catalog.agents.length)
              : STRINGS.settings.harnesses.registrySummaryUnsynced}
          </span>
          <button
            type="button"
            className="quiet-button"
            disabled={busy}
            onClick={() => void syncOfficialRegistry()}
          >
            {busyAction === 'sync'
              ? STRINGS.settings.harnesses.syncing
              : catalog.synced_at_ms !== null
                ? STRINGS.settings.harnesses.refreshRegistry
                : STRINGS.settings.harnesses.syncRegistry}
          </button>
        </div>
        {catalog.agents.length > 0 && (
          <input
            aria-label={STRINGS.settings.harnesses.filterRegistry}
            value={filter}
            placeholder={STRINGS.settings.harnesses.searchSyncedAgentsPlaceholder(catalog.agents.length)}
            onChange={(e) => setFilter(e.currentTarget.value)}
          />
        )}
        {pendingConsent !== null && (
          <div className="nav-group" role="alert">
            <p className="muted-block">
              <strong>{STRINGS.settings.harnesses.runnerConsentTitle(pendingConsent.runner)}</strong> {STRINGS.settings.harnesses.runnerConsentBody(pendingConsent.id, pendingConsent.name)}
              <code>{formatCommandLine(pendingConsent.command, pendingConsent.args)}</code>.
              {!pendingConsent.runnerAvailable && STRINGS.settings.harnesses.runnerPathWarning(pendingConsent.runner)}
            </p>
            <div className="secret-tools">
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  void saveResolvedAgent(
                    pendingConsent.id,
                    pendingConsent.command,
                    pendingConsent.args,
                  )
                }
              >
                {STRINGS.settings.harnesses.confirmAndAdd}
              </button>
              <button
                type="button"
                className="quiet-button"
                disabled={busy}
                onClick={() => setPendingConsent(null)}
              >
                {STRINGS.common.actions.cancel}
              </button>
            </div>
          </div>
        )}
        {registryItems.length > 0 && (
          <div className="registry-list" role="list" aria-label={STRINGS.settings.harnesses.registryAgents}>
            {registryItems.map((agent) => {
              const badge =
                agent.resolution.kind === 'local_binary'
                  ? STRINGS.settings.harnesses.pathBadge
                  : agent.resolution.kind === 'package_runner'
                    ? STRINGS.settings.harnesses.runnerBadge(agent.resolution.runner)
                    : STRINGS.settings.harnesses.manualBadge
              return (
                <div key={agent.id} className="registry-card" role="listitem">
                  <div>
                    <strong>{agent.name}</strong>{' '}
                    <code className="muted-inline">{agent.id}</code>{' '}
                    <span className="badge-inline">{badge}</span>
                    {agent.version && <span className="muted-inline">{STRINGS.settings.harnesses.versionSuffix(agent.version)}</span>}
                    {agent.description && <p className="muted-block">{agent.description}</p>}
                  </div>
                  <button
                    type="button"
                    className="quiet-button"
                    disabled={busy}
                    onClick={() => handleRegistryPick(agent)}
                  >
                    {agent.resolution.kind === 'unavailable' ? STRINGS.settings.harnesses.prefill : STRINGS.settings.harnesses.add}
                  </button>
                </div>
              )
            })}
          </div>
        )}
      </div>

      {status !== '' && (
        <p role="status" className="muted-block">
          {status}
        </p>
      )}
    </section>
  )
}
