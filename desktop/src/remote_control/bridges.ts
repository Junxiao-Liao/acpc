import type { Sidecar } from '../local/local_sidecar'
import { STRINGS } from '../strings'
import { type BridgeState, openLocalBridge } from './bridge'
import type { RemoteAccounts } from './remote_account'
import { forgetShared, isSharedWith, rememberShared } from './shared_sessions'

export type BridgeStatus = { state: BridgeState; address: string }

export type BridgeAnswer = { ok: boolean; error: string | null }

type Bridge = { status: BridgeStatus; close: () => void }

type ConnectRequest = {
  sidecar: Sidecar
  workspace: string
  sessionId: string
  harness: unknown
}

const refused = (error: string): BridgeAnswer => ({ ok: false, error })

export function createLocalBridges(
  account: RemoteAccounts,
  onChange: (sessionId: string, status: BridgeStatus | null) => void,
) {
  const bridges = new Map<string, Bridge>()

  const disconnect = (sessionId: string): boolean => {
    const bridge = bridges.get(sessionId)
    if (bridge === undefined) return false
    bridges.delete(sessionId)
    bridge.close()
    onChange(sessionId, null)
    return true
  }

  const keepOpen = (
    request: ConnectRequest,
    { address, email, token }: ReturnType<RemoteAccounts['read']>,
    first: 'connecting' | 'reconnecting',
  ) =>
    new Promise<{ state: BridgeState; reason: string }>((resolve) => {
      const { sidecar, workspace, sessionId, harness } = request
      const bridge: Bridge = {
        status: { state: first, address },
        close: () => {
          opened.close()
          resolve({ state: 'ended', reason: '' })
        },
      }
      bridges.set(sessionId, bridge)
      const opened = openLocalBridge({
        sidecar,
        sessionId,
        harness: typeof harness === 'string' && harness !== '' ? harness : 'local',
        cwd: workspace,
        origin: address,
        token,
        first,
        onState: (state, reason) => {
          bridge.status = { state, address }
          if (state === 'on') rememberShared(sessionId, { address, email })
          if (state === 'ended') forgetShared(sessionId)
          resolve({ state, reason })
          if (bridges.get(sessionId) === bridge) onChange(sessionId, bridge.status)
        },
      })
    })

  const connect = async (request: ConnectRequest): Promise<BridgeAnswer> => {
    const known = account.read()
    if (known.address === '' || known.token === '') return refused(STRINGS.bridge.signInFirst)
    disconnect(request.sessionId)
    const { state, reason } = await keepOpen(request, known, 'connecting')
    if (state === 'on') return { ok: true, error: null }
    if (state === 'refused') account.forgetToken()
    if (bridges.get(request.sessionId)?.status.state === state) disconnect(request.sessionId)
    return refused(
      reason === '' ? STRINGS.bridge.problems[state] : STRINGS.bridge.notAcceptedBecause(reason),
    )
  }

  const connectAgain = (request: ConnectRequest): void => {
    const { sessionId } = request
    const known = account.read()
    if (known.token === '' || bridges.has(sessionId) || !isSharedWith(sessionId, known)) return
    void keepOpen(request, known, 'reconnecting')
    onChange(sessionId, bridges.get(sessionId)?.status ?? null)
  }

  return {
    connect,
    connectAgain,
    stop: (sessionId: string): boolean => {
      forgetShared(sessionId)
      return disconnect(sessionId)
    },
    status: (sessionId: string): BridgeStatus | null => bridges.get(sessionId)?.status ?? null,
    closeAll: () => {
      for (const bridge of bridges.values()) bridge.close()
      bridges.clear()
    },
  }
}

export type LocalBridges = ReturnType<typeof createLocalBridges>
