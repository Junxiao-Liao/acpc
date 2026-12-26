import { ArrowUp } from 'lucide-react'

import { classNames } from '../../../interface/classNames'
import { Spinner } from '../../../interface/feedback/Spinner'
import { Icon } from '../../../interface/Icon'
import { Tooltip } from '../../../interface/overlays/Tooltip'
import { StopIcon } from '../../../interface/StopIcon'
import { STRINGS } from '../../../strings'
import type { StopTurn } from '../useStopTurn'

const ROUND =
  'ml-1 inline-flex size-8.5 shrink-0 items-center justify-center rounded-full transition-colors touch:size-11'

export function SendButton({
  empty,
  disabled,
  sending,
  turn,
}: {
  empty: boolean
  disabled: boolean
  sending: boolean
  turn?: StopTurn
}) {
  if (turn !== undefined && (empty || (disabled && !sending)))
    return (
      <Tooltip label={STRINGS.chat.composer.stop} side="top">
        <button
          type="button"
          aria-label={STRINGS.chat.composer.stop}
          disabled={turn.stopping}
          onClick={turn.stop}
          className={classNames(ROUND, 'bg-text text-canvas enabled:hover:opacity-85')}
        >
          {turn.stopping ? <Spinner /> : <Icon icon={StopIcon} />}
        </button>
      </Tooltip>
    )
  return (
    <button
      type="submit"
      aria-label={STRINGS.chat.composer.send}
      disabled={disabled || empty}
      className={classNames(
        ROUND,
        'bg-accent text-on-accent enabled:hover:bg-accent-hover disabled:bg-surface-selected disabled:text-text-tertiary',
      )}
    >
      {sending ? <Spinner /> : <Icon icon={ArrowUp} size="medium" />}
    </button>
  )
}
