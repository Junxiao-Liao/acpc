import { remoteOrigin } from '../remote_origin'
import { STRINGS } from '../strings'
import type { BridgeAnswer } from './bridges'
import type { RemoteAccounts } from './remote_account'
import { checkToken, requestToken } from './server_requests'

const TEXT = STRINGS.bridge
const DONE: BridgeAnswer = { ok: true, error: null }

const refused = (error: string): BridgeAnswer => ({ ok: false, error })

const typed = (value: unknown): string => (typeof value === 'string' ? value.trim() : '')

export function createSignIn(account: RemoteAccounts) {
  return {
    withPassword: async (
      address: unknown,
      name: unknown,
      password: unknown,
    ): Promise<BridgeAnswer> => {
      const origin = remoteOrigin(address)
      if (origin === null) return refused(STRINGS.serverWindow.invalidAddress)
      const answer = await requestToken(
        origin,
        typed(name),
        typeof password === 'string' ? password : '',
      )
      if (typeof answer === 'string')
        return refused(answer === 'refused' ? TEXT.wrongNameOrPassword : TEXT.problems.unreachable)
      if ('tryAgainInSeconds' in answer) return refused(TEXT.tryAgainIn(answer.tryAgainInSeconds))
      account.remember({ address: origin, name: typed(name), token: answer.token })
      return DONE
    },
    withToken: async (address: unknown, token: unknown): Promise<BridgeAnswer> => {
      const origin = remoteOrigin(address)
      if (origin === null) return refused(STRINGS.serverWindow.invalidAddress)
      const answer = await checkToken(origin, typed(token))
      if (answer !== 'valid') return refused(TEXT.problems[answer])
      account.remember({ address: origin, name: '', token: typed(token) })
      return DONE
    },
  }
}
