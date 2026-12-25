import { type BridgeState, openLocalBridge } from './local_bridge'
import type { Sidecar } from './local_sidecar'
import { createRemoteAccount } from './remote_account'
import { remoteOrigin } from './remote_origin'
import { STRINGS } from './strings'

export type BridgeStatus = { state: BridgeState; address: string }

export type BridgeAnswer = { ok: boolean; error: string | null }

type Bridge = { status: BridgeStatus; close: () => void }

type ConnectRequest = {
  sidecar: Sidecar
  workspace: string
  sessionId: string
  harness: unknown
  hostOrigin: unknown
  token: unknown
}

const SHORTEST_TOKEN = 8

const refused = (error: string): BridgeAnswer => ({ ok: false, error })

export function createLocalBridges(
  onChange: (sessionId: string, status: BridgeStatus | null) => void,
) {
  const account = createRemoteAccount()
  const bridges = new Map<string, Bridge>()

  const disconnect = (sessionId: string): boolean => {
    const bridge = bridges.get(sessionId)
    if (bridge === undefined) return false
    bridges.delete(sessionId)
    bridge.close()
    onChange(sessionId, null)
    return true
  }

  const keepOpen = (request: ConnectRequest, address: string, token: string) =>
    new Promise<BridgeState>((resolve) => {
      const { sidecar, workspace, sessionId, harness } = request
      const bridge: Bridge = {
        status: { state: 'connecting', address },
        close: () => {
          opened.close()
          resolve('ended')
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
        onState: (state) => {
          bridge.status = { state, address }
          resolve(state)
          if (bridges.get(sessionId) === bridge) onChange(sessionId, bridge.status)
        },
      })
    })

  const tokenFor = (address: string, typed: unknown): string => {
    const known = account.read()
    const token = typeof typed === 'string' ? typed.trim() : ''
    return token === '' && known.address === address ? known.token : token
  }

  const connect = async (request: ConnectRequest): Promise<BridgeAnswer> => {
    const address = remoteOrigin(request.hostOrigin)
    if (address === null) return refused(STRINGS.bridge.hostMustBeHttps)
    const token = tokenFor(address, request.token)
    if (token.length < SHORTEST_TOKEN) return refused(STRINGS.bridge.bearerTokenRequired)
    disconnect(request.sessionId)
    const state = await keepOpen(request, address, token)
    if (state === 'on') {
      account.remember({ address, token })
      return { ok: true, error: null }
    }
    if (bridges.get(request.sessionId)?.status.state === state) disconnect(request.sessionId)
    return refused(STRINGS.bridge.problems[state])
  }

  return {
    connect,
    disconnect,
    status: (sessionId: string): BridgeStatus | null => bridges.get(sessionId)?.status ?? null,
    account: () => {
      const { address, token } = account.read()
      return { address, hasToken: token !== '' }
    },
    closeAll: () => {
      for (const bridge of bridges.values()) bridge.close()
      bridges.clear()
    },
  }
}
