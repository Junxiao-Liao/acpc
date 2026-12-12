import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type {
  Harness,
  HarnessInput,
  RegistryAgentCandidate,
  RegistryCatalogSnapshot,
} from './api'
import { requireData, requireSuccess } from './api'

type Props = {
  harnesses: Harness[]
  onChanged: () => Promise<void>
  onClose: () => void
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

function splitTokens(text: string): string[] {
  return text
    .trim()
    .split(/\s+/)
    .filter((token) => token.length > 0)
}

function buildHarnessInput(
  command: string,
  argsText: string,
  envText: string,
  loginText: string,
  consumerSub: boolean,
): { ok: true; input: HarnessInput } | { ok: false; error: string } {
  const trimmedCmd = command.trim()
  if (trimmedCmd === '') return { ok: false, error: 'Command is required.' }
  const env: Record<string, string> = {}
  for (const pair of envText.split(',').map((s) => s.trim()).filter(Boolean)) {
    const eq = pair.indexOf('=')
    if (eq <= 0) return { ok: false, error: `Invalid env entry "${pair}". Use KEY=VALUE.` }
    env[pair.slice(0, eq).trim()] = pair.slice(eq + 1).trim()
  }
  const loginTokens = splitTokens(loginText)
  const login =
    loginTokens.length > 0 ? { command: loginTokens[0], args: loginTokens.slice(1) } : null
  return {
    ok: true,
    input: {
      command: trimmedCmd,
      args: splitTokens(argsText),
      env,
      login,
      consumer_subscription: consumerSub,
    },
  }
}

export function HarnessesPanel({ harnesses, onChanged, onClose }: Props) {
  const api = window.acpcLocal
  const [catalog, setCatalog] = useState<RegistryCatalogSnapshot>({ synced_at_ms: null, agents: [] })
  const [filter, setFilter] = useState('')
  const [pendingConsent, setPendingConsent] = useState<PendingConsent | null>(null)
  const [id, setId] = useState('')
  const [command, setCommand] = useState('')
  const [argsText, setArgsText] = useState('')
  const [envText, setEnvText] = useState('')
  const [loginText, setLoginText] = useState('')
  const [consumerSub, setConsumerSub] = useState(false)
  const [probeStatus, setProbeStatus] = useState<string>('')
  const [status, setStatus] = useState('')
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (api === undefined) return
    void api.registryCatalog().then((reply) => {
      if (reply.status === 200 && reply.data !== null) setCatalog(reply.data)
    })
  }, [api])

  const loadForEdit = (item: Harness) => {
    setId(item.id)
    setCommand(item.command)
    setArgsText(item.args.join(' '))
    setEnvText(
      Object.entries(item.env)
        .map(([k, v]) => `${k}=${v}`)
        .join(', '),
    )
    setLoginText(item.login ? [item.login.command, ...item.login.args].join(' ') : '')
    setConsumerSub(item.consumer_subscription)
    setProbeStatus('')
    setStatus('')
  }

  const syncOfficialRegistry = async () => {
    if (api === undefined || busy) return
    setBusy(true)
    setStatus('Syncing official ACP Registry...')
    try {
      const reply = requireData(requireSuccess(await api.syncRegistry()))
      setCatalog(reply)
      setStatus(`Synced ${reply.agents.length} agent(s) from the official ACP Registry.`)
    } catch {
      setStatus('Could not reach the official ACP Registry.')
    } finally {
      setBusy(false)
    }
  }

  const saveResolvedAgent = async (agentId: string, cmd: string, args: string[]) => {
    if (api === undefined || busy) return
    setBusy(true)
    try {
      const payload: HarnessInput = {
        command: cmd,
        args,
        env: {},
        login: null,
        consumer_subscription: false,
      }
      requireSuccess(await api.saveHarness(agentId, payload))
      await onChanged()
      setPendingConsent(null)
      setStatus(`Added ${agentId}.`)
    } catch {
      setStatus(`Could not add ${agentId}.`)
    } finally {
      setBusy(false)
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
    setId(agent.id)
    setCommand(res.expected_binary ?? '')
    setArgsText(res.suggested_args.join(' '))
    setEnvText('')
    setLoginText('')
    setConsumerSub(false)
    const link = agent.website ?? agent.repository
    setStatus(link ? `Prefilled ${agent.id}. Install info: ${link}` : `Prefilled ${agent.id}.`)
  }

  const probeConfigured = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusy(true)
    setStatus(`Testing ACP handshake for ${item.id}...`)
    try {
      const reply = requireData(
        requireSuccess(
          await api.probeHarness({
            command: item.command,
            args: item.args,
            env: item.env,
            login: item.login,
            consumer_subscription: item.consumer_subscription,
          }),
        ),
      )
      setStatus(
        reply.ok
          ? `Test ${item.id}: OK · ${reply.summary}`
          : `Test ${item.id} failed: ${reply.error}`,
      )
    } catch {
      setStatus(`Test ${item.id} failed.`)
    } finally {
      setBusy(false)
    }
  }

  const probeForm = async () => {
    if (api === undefined || busy) return
    const built = buildHarnessInput(command, argsText, envText, loginText, consumerSub)
    if (!built.ok) {
      setProbeStatus(built.error)
      return
    }
    setBusy(true)
    setProbeStatus('Running ACP initialize handshake...')
    try {
      const reply = requireData(requireSuccess(await api.probeHarness(built.input)))
      setProbeStatus(reply.ok ? `OK · ${reply.summary}` : `Failed: ${reply.error}`)
    } catch {
      setProbeStatus('ACP handshake request failed.')
    } finally {
      setBusy(false)
    }
  }

  const removeHarness = async (targetId: string) => {
    if (api === undefined || busy) return
    setBusy(true)
    try {
      requireSuccess(await api.deleteHarness(targetId))
      await onChanged()
      setStatus(`Removed ${targetId}.`)
    } catch {
      setStatus(`Could not remove ${targetId}.`)
    } finally {
      setBusy(false)
    }
  }

  const saveForm = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    const trimmedId = id.trim()
    if (trimmedId === '') {
      setStatus('Harness ID is required.')
      return
    }
    const built = buildHarnessInput(command, argsText, envText, loginText, consumerSub)
    if (!built.ok) {
      setStatus(built.error)
      return
    }

    setBusy(true)
    try {
      requireSuccess(await api.saveHarness(trimmedId, built.input))
      await onChanged()
      setId('')
      setCommand('')
      setArgsText('')
      setEnvText('')
      setLoginText('')
      setConsumerSub(false)
      setProbeStatus('')
      setStatus(`Saved harness "${trimmedId}".`)
    } catch {
      setStatus('Could not save harness. Check ID characters and command.')
    } finally {
      setBusy(false)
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

  return (
    <section className="create-panel" aria-label="Local ACP Harnesses">
      <div className="panel-header-row">
        <strong>Local ACP Harnesses (shared Turso DB)</strong>
        <button type="button" className="quiet-button" onClick={onClose}>
          Close
        </button>
      </div>
      {harnesses.length > 0 && (
        <ul className="nav-list">
          {harnesses.map((item) => (
            <li key={item.id} className="panel-header-row">
              <span>
                <strong>{item.id}</strong>{' '}
                <code>{[item.command, ...item.args].join(' ')}</code>
                {item.consumer_subscription && ' · consumer-sub'}
              </span>
              <span className="secret-tools">
                <button type="button" className="quiet-button" disabled={busy} onClick={() => void probeConfigured(item)}>
                  Test
                </button>
                <button type="button" className="quiet-button" disabled={busy} onClick={() => loadForEdit(item)}>
                  Edit
                </button>
                <button type="button" className="quiet-button" disabled={busy} onClick={() => void removeHarness(item.id)}>
                  Remove
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}
      <div className="nav-group">
        <div className="panel-header-row">
          <span className="muted-block">
            ACP Registry ({catalog.synced_at_ms !== null ? `${catalog.agents.length} cached · local PATH first` : 'not synced · zero automatic fetches'})
          </span>
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void syncOfficialRegistry()}>
            {catalog.synced_at_ms !== null ? 'Refresh ACP Registry' : 'Sync ACP Registry'}
          </button>
        </div>
        {catalog.agents.length > 0 && (
          <input
            aria-label="Filter ACP Registry"
            value={filter}
            placeholder="Filter synced agents..."
            onChange={(e) => setFilter(e.currentTarget.value)}
          />
        )}
        {pendingConsent !== null && (
          <div className="nav-group" role="alert">
            <p className="muted-block">
              <strong>Confirm {pendingConsent.runner} runner consent:</strong> {pendingConsent.id} ({pendingConsent.name}) is not on local PATH and will run{' '}
              <code>{[pendingConsent.command, ...pendingConsent.args].join(' ')}</code>.
              {!pendingConsent.runnerAvailable && ` Warning: ${pendingConsent.runner} was not detected on PATH.`}
            </p>
            <div className="secret-tools">
              <button
                type="button"
                disabled={busy}
                onClick={() => void saveResolvedAgent(pendingConsent.id, pendingConsent.command, pendingConsent.args)}
              >
                Confirm & Add
              </button>
              <button type="button" className="quiet-button" disabled={busy} onClick={() => setPendingConsent(null)}>
                Cancel
              </button>
            </div>
          </div>
        )}
        {registryItems.length > 0 && (
          <div className="secret-tools">
            {registryItems.slice(0, 24).map((agent) => {
              const badge =
                agent.resolution.kind === 'local_binary'
                  ? 'PATH'
                  : agent.resolution.kind === 'package_runner'
                    ? `${agent.resolution.runner} · consent`
                    : 'manual'
              return (
                <button
                  key={agent.id}
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => handleRegistryPick(agent)}
                >
                  + {agent.id} ({badge})
                </button>
              )
            })}
          </div>
        )}
      </div>
      <form className="create-form" onSubmit={(event) => void saveForm(event)}>
        <label htmlFor="harness-id">Harness ID</label>
        <input id="harness-id" value={id} placeholder="e.g. lh, codex, claude" onChange={(e) => setId(e.currentTarget.value)} required />
        <label htmlFor="harness-cmd">Command</label>
        <input id="harness-cmd" value={command} placeholder="e.g. lh" onChange={(e) => setCommand(e.currentTarget.value)} required />
        <label htmlFor="harness-args">Arguments (space-separated)</label>
        <input id="harness-args" value={argsText} placeholder="e.g. acp" onChange={(e) => setArgsText(e.currentTarget.value)} />
        <label htmlFor="harness-env">Environment (KEY=VALUE, comma-separated)</label>
        <input id="harness-env" value={envText} placeholder="optional" onChange={(e) => setEnvText(e.currentTarget.value)} />
        <label htmlFor="harness-login">Login command (optional)</label>
        <input id="harness-login" value={loginText} placeholder="e.g. claude login" onChange={(e) => setLoginText(e.currentTarget.value)} />
        <label>
          <input type="checkbox" checked={consumerSub} onChange={(e) => setConsumerSub(e.currentTarget.checked)} /> Consumer subscription (shows ToS warning as worker)
        </label>
        <div className="secret-tools">
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void probeForm()}>
            Test ACP handshake
          </button>
          <button type="submit" disabled={busy}>
            Save harness
          </button>
        </div>
        {probeStatus !== '' && <p role="status" className="muted-block">{probeStatus}</p>}
      </form>
      {status !== '' && <p role="status" className="muted-block">{status}</p>}
    </section>
  )
}

export async function refreshHarnessesAndSettings() {
  const api = window.acpcLocal
  if (api === undefined) return null
  const [h, s, p] = await Promise.all([api.harnesses(), api.settings(), api.profiles()])
  return {
    harnesses: requireData(requireSuccess(h)),
    settings: requireData(requireSuccess(s)),
    profiles: requireData(requireSuccess(p)),
  }
}
