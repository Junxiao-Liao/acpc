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
    setStatus(`Editing "${item.id}".`)
  }

  const syncOfficialRegistry = async () => {
    if (api === undefined || busy) return
    setBusyAction('sync')
    setStatus('Syncing official ACP Registry...')
    try {
      const reply = requireData(requireSuccess(await api.syncRegistry()))
      setCatalog(reply)
      setStatus(`Synced ${reply.agents.length} agent(s) from the official ACP Registry.`)
    } catch (error) {
      setStatus(errorMessage(error, 'Could not reach the official ACP Registry.'))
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
      setStatus(`Added "${agentId}". Use Test & Probe to discover its models, or proceed to Tiers/Models.`)
    } catch (error) {
      setStatus(errorMessage(error, `Could not add ${agentId}.`))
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
    setStatus(link ? `Prefilled "${agent.id}". Install guide: ${link}` : `Prefilled "${agent.id}".`)
  }

  const probeConfigured = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(`Probing "${item.id}" & discovering models...`)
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
        setStatus(`Probe "${item.id}": OK · ${reply.summary} (${modelCount} model(s) cached)`)
      } else {
        setStatus(`Probe "${item.id}" failed: ${reply.error}`)
      }
    } catch (error) {
      setStatus(errorMessage(error, `Probe "${item.id}" failed.`))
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
    setProbeStatus('Testing ACP handshake & discovering models...')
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
        setProbeStatus(`OK · ${reply.summary}`)
      } else {
        setProbeStatus(`Failed: ${reply.error}`)
      }
    } catch (error) {
      setProbeStatus(errorMessage(error, 'ACP handshake request failed.'))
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
      setStatus(`Removed "${targetId}".`)
    } catch (error) {
      setStatus(errorMessage(error, `Could not remove ${targetId}.`))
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
      setStatus(`Saved harness "${built.id}".`)
    } catch (error) {
      setStatus(errorMessage(error, 'Could not save harness. Check ID characters and command.'))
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
    <section className="create-panel" aria-label="Local ACP Harnesses">
      <div className="panel-header-row">
        <strong>Step 1 · Local ACP Harnesses</strong>
        <div className="secret-tools">
          {onNextStep && harnesses.length > 0 && (
            <button type="button" className="quiet-button" onClick={onNextStep}>
              Next: Tiers &amp; Models →
            </button>
          )}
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

      {harnesses.length > 0 && (
        <ul className="nav-list">
          {harnesses.map((item) => (
            <li key={item.id} className="panel-header-row">
              <span>
                <strong>{item.id}</strong>{' '}
                <code>{formatCommandLine(item.command, item.args)}</code>{' '}
                <span className="badge-inline">
                  {item.default_model ? `model: ${item.default_model}` : 'agent default'}
                </span>
                {item.models && item.models.length > 0 && (
                  <span className="muted-inline"> · {item.models.length} models</span>
                )}
                {item.consumer_subscription && <span className="muted-inline"> · consumer-sub</span>}
              </span>
              <span className="secret-tools">
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => void probeConfigured(item)}
                >
                  {busyAction === `probe:${item.id}` ? 'Probing...' : 'Test & Probe'}
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => loadForEdit(item)}
                >
                  Edit
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => void removeHarness(item.id)}
                >
                  Remove
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}

      <form className="create-form" onSubmit={(event) => void saveForm(event)}>
        <div className="panel-header-row">
          <strong>{editingId ? `Edit Harness "${editingId}"` : 'Add Custom ACP Harness'}</strong>
          {editingId && (
            <button type="button" className="quiet-button" disabled={busy} onClick={resetForm}>
              Cancel edit
            </button>
          )}
        </div>
        <label htmlFor="harness-cmd">
          Command {derivedId !== '' && <span className="muted-inline">→ id: {derivedId}</span>}
        </label>
        <input
          id="harness-cmd"
          value={commandLine}
          placeholder="e.g. lh, codex-acp (bare commands auto-probe `<cmd> acp`)"
          onChange={(e) => setCommandLine(e.currentTarget.value)}
          required
        />
        <label htmlFor="harness-model">Default model (optional)</label>
        <div className="model-field-row">
          <input
            id="harness-model"
            list="harness-form-models"
            value={defaultModel}
            placeholder={
              formModelOptions.length > 0
                ? `Pick from ${formModelOptions.length} discovered model(s) or type ID...`
                : 'Leave blank for agent default (or click Test & Discover)'
            }
            onChange={(e) => setDefaultModel(e.currentTarget.value)}
          />
          <datalist id="harness-form-models">
            {formModelOptions.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name !== m.id ? `${m.name} (${m.id})` : m.id}
              </option>
            ))}
          </datalist>
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void probeForm()}>
            {busyAction === 'probe-form' ? 'Probing...' : 'Test & Discover'}
          </button>
        </div>

        <details
          className="advanced-details"
          open={showAdvanced}
          onToggle={(e) => setShowAdvanced(e.currentTarget.open)}
        >
          <summary>Advanced options (Harness ID, Env, Login, Consumer sub)</summary>
          <div className="create-form">
            <label htmlFor="harness-id">Harness ID override (auto-derived when blank)</label>
            <input
              id="harness-id"
              value={idOverride}
              placeholder={derivedId || 'e.g. lh, codex, claude'}
              onChange={(e) => setIdOverride(e.currentTarget.value)}
            />
            <label htmlFor="harness-env">
              Environment (KEY=VALUE per line or comma-separated — replaces inherited env when set)
            </label>
            <textarea
              id="harness-env"
              rows={2}
              value={envText}
              placeholder="Optional: API_KEY=..."
              onChange={(e) => setEnvText(e.currentTarget.value)}
            />
            <label htmlFor="harness-login">Login command (optional)</label>
            <input
              id="harness-login"
              value={loginText}
              placeholder="e.g. claude login"
              onChange={(e) => setLoginText(e.currentTarget.value)}
            />
            <label>
              <input
                type="checkbox"
                checked={consumerSub}
                onChange={(e) => setConsumerSub(e.currentTarget.checked)}
              />{' '}
              Consumer subscription (shows ToS notice when assigned to automated workers)
            </label>
          </div>
        </details>

        <div className="secret-tools">
          <button type="submit" disabled={busy}>
            {busyAction === 'save-form'
              ? 'Saving...'
              : editingId
                ? 'Update harness'
                : 'Save harness'}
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
            Official ACP Registry (
            {catalog.synced_at_ms !== null
              ? `${catalog.agents.length} cached · local PATH first`
              : 'not synced · zero automatic fetches'}
            )
          </span>
          <button
            type="button"
            className="quiet-button"
            disabled={busy}
            onClick={() => void syncOfficialRegistry()}
          >
            {busyAction === 'sync'
              ? 'Syncing...'
              : catalog.synced_at_ms !== null
                ? 'Refresh ACP Registry'
                : 'Sync ACP Registry'}
          </button>
        </div>
        {catalog.agents.length > 0 && (
          <input
            aria-label="Filter ACP Registry"
            value={filter}
            placeholder={`Search ${catalog.agents.length} synced agents by name, ID, or description...`}
            onChange={(e) => setFilter(e.currentTarget.value)}
          />
        )}
        {pendingConsent !== null && (
          <div className="nav-group" role="alert">
            <p className="muted-block">
              <strong>Confirm {pendingConsent.runner} runner consent:</strong> {pendingConsent.id} (
              {pendingConsent.name}) is not on local PATH and will run{' '}
              <code>{formatCommandLine(pendingConsent.command, pendingConsent.args)}</code>.
              {!pendingConsent.runnerAvailable &&
                ` Warning: ${pendingConsent.runner} was not detected on PATH.`}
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
                Confirm &amp; Add
              </button>
              <button
                type="button"
                className="quiet-button"
                disabled={busy}
                onClick={() => setPendingConsent(null)}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        {registryItems.length > 0 && (
          <div className="registry-list" role="list" aria-label="ACP Registry agents">
            {registryItems.map((agent) => {
              const badge =
                agent.resolution.kind === 'local_binary'
                  ? 'PATH'
                  : agent.resolution.kind === 'package_runner'
                    ? `${agent.resolution.runner} · consent`
                    : 'manual'
              return (
                <div key={agent.id} className="registry-card" role="listitem">
                  <div>
                    <strong>{agent.name}</strong>{' '}
                    <code className="muted-inline">{agent.id}</code>{' '}
                    <span className="badge-inline">{badge}</span>
                    {agent.version && <span className="muted-inline"> v{agent.version}</span>}
                    {agent.description && <p className="muted-block">{agent.description}</p>}
                  </div>
                  <button
                    type="button"
                    className="quiet-button"
                    disabled={busy}
                    onClick={() => handleRegistryPick(agent)}
                  >
                    {agent.resolution.kind === 'unavailable' ? 'Prefill' : '+ Add'}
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
