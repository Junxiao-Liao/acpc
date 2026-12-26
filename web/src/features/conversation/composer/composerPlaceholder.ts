import type { SessionControls } from '../../../hosted/types'
import { STRINGS } from '../../../strings'
import { researchRuns, researchTakesText } from '../research/researchRows'
import type { Row } from '../timeline/rows'
import type { StopTurn } from '../useStopTurn'

export function composerPlaceholder({
  starting,
  turn,
  rows,
  controls,
}: {
  starting: boolean
  turn: StopTurn | undefined
  rows: readonly Row[]
  controls: SessionControls | undefined
}): string | undefined {
  if (starting) return STRINGS.home.placeholder
  if (turn === undefined || turn.stopping) return undefined
  if (researchTakesText(rows)) return STRINGS.research.addPlaceholder
  if (researchRuns(rows) || controls?.takes_input_during_turn === undefined) return undefined
  return controls.takes_input_during_turn
    ? STRINGS.chat.composer.addToAnswer
    : STRINGS.chat.composer.stopsAnswer
}
