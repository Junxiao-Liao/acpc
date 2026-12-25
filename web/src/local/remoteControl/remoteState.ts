import type { DotState } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { BridgeState, BridgeStatus } from '../api'

const TEXT = STRINGS.remoteControl

type ShownState = { name: string; dot: DotState | null; open: boolean }

const SHOWN: Record<BridgeState, ShownState> = {
  connecting: { name: TEXT.connecting, dot: 'waiting', open: true },
  on: { name: TEXT.on, dot: 'online', open: true },
  reconnecting: { name: TEXT.reconnecting, dot: 'waiting', open: true },
  ended: { name: TEXT.interrupted, dot: 'failed', open: false },
  refused: { name: TEXT.interrupted, dot: 'failed', open: false },
  not_accepted: { name: TEXT.interrupted, dot: 'failed', open: false },
  unreachable: { name: TEXT.interrupted, dot: 'failed', open: false },
}

const OFF: ShownState = { name: TEXT.name, dot: null, open: false }

export const shownState = (status: BridgeStatus | null): ShownState =>
  status === null ? OFF : (SHOWN[status.state] ?? OFF)

const PROBLEMS: Partial<Record<BridgeState, string>> = TEXT.problems

export const remoteProblem = (status: BridgeStatus | null): string | undefined =>
  status === null ? undefined : PROBLEMS[status.state]
