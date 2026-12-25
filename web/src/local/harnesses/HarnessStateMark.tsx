import { Spinner } from '../../interface/feedback/Spinner'
import { type DotState, StatusDot } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { HarnessState } from './harnessChecks'

const DOTS: Record<HarnessState['state'], DotState | null> = {
  checking: null,
  ready: 'online',
  signIn: 'waiting',
  absent: 'offline',
  failed: 'failed',
}

export function HarnessStateMark({ state }: { state: HarnessState['state'] }) {
  const dot = DOTS[state]
  return (
    <span className="flex items-center gap-2 text-meta text-text-secondary">
      {dot === null ? <Spinner className="[&>svg]:size-3.5" /> : <StatusDot state={dot} />}
      {STRINGS.harnesses.states[state]}
    </span>
  )
}
