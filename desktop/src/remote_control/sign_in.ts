import { remoteOrigin } from '../remote_origin'
import { STRINGS } from '../strings'
import type { BridgeAnswer } from './bridges'
import type { RemoteAccounts } from './remote_account'
import { checkToken, exchangeCode, requestCode } from './server_requests'

const TEXT = STRINGS.bridge
const DONE: BridgeAnswer = { ok: true, error: null }

const refused = (error: string): BridgeAnswer => ({ ok: false, error })

const typed = (value: unknown): string => (typeof value === 'string' ? value.trim() : '')

export function createSignIn(account: RemoteAccounts) {
  return {
    sendCode: async (address: unknown, email: unknown): Promise<BridgeAnswer> => {
      const origin = remoteOrigin(address)
      if (origin === null) return refused(STRINGS.serverWindow.invalidAddress)
      return (await requestCode(origin, typed(email))) ? DONE : refused(TEXT.problems.unreachable)
    },
    withCode: async (address: unknown, email: unknown, code: unknown): Promise<BridgeAnswer> => {
      const origin = remoteOrigin(address)
      if (origin === null) return refused(STRINGS.serverWindow.invalidAddress)
      const answer = await exchangeCode(origin, typed(email), typed(code))
      if (typeof answer === 'string')
        return refused(answer === 'refused' ? TEXT.wrongCode : TEXT.problems.unreachable)
      account.remember({ address: origin, email: typed(email), token: answer.token })
      return DONE
    },
    withToken: async (address: unknown, token: unknown): Promise<BridgeAnswer> => {
      const origin = remoteOrigin(address)
      if (origin === null) return refused(STRINGS.serverWindow.invalidAddress)
      const answer = await checkToken(origin, typed(token))
      if (answer !== 'valid') return refused(TEXT.problems[answer])
      account.remember({ address: origin, email: '', token: typed(token) })
      return DONE
    },
  }
}
