import { useMemo } from 'react'

import { STRINGS } from '../../../strings'
import type { Row } from '../timeline/rows'
import { turnsOf } from '../timeline/turns'
import { TurnView } from './TurnView'

export function Transcript({
  label = STRINGS.chat.transcript.label,
  asker,
  rows,
  active,
}: {
  label?: string
  asker?: string
  rows: readonly Row[]
  active: boolean
}) {
  const turns = useMemo(() => turnsOf(rows), [rows])
  return (
    <ol aria-label={label} className="transcript">
      {turns.map((turn, index) => {
        const latest = index === turns.length - 1
        return (
          <TurnView
            key={turn.key}
            turn={turn}
            asker={asker}
            active={active && latest}
            latest={latest}
          />
        )
      })}
    </ol>
  )
}
