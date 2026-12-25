import type { SessionConfigChoice } from '../../hosted/types'
import { PillButton } from '../../interface/actions/PillButton'
import { classNames } from '../../interface/classNames'
import { Menu, MenuChoices } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import { isDangerousMode, namedMode } from './approvalModes'

export function ApprovalModeMenu({
  modes,
  current,
  disabled,
  onChange,
}: {
  modes: readonly SessionConfigChoice[]
  current: string | undefined
  disabled: boolean
  onChange: (mode: string) => void
}) {
  const choices = modes.map(namedMode)
  const shown = choices.find(({ value }) => value === current) ?? choices[0]
  if (shown === undefined) return null
  return (
    <Menu
      side="top"
      align="end"
      trigger={
        <PillButton
          opens
          disabled={disabled}
          aria-label={STRINGS.chat.conversation.modeLabel(shown.name)}
          className={classNames('shrink-0', isDangerousMode(shown) && 'text-danger')}
        >
          {shown.name}
        </PillButton>
      }
    >
      <MenuChoices
        value={shown.value}
        choices={choices.map((mode) => ({
          value: mode.value,
          label: mode.name,
          description: mode.description,
          danger: isDangerousMode(mode),
        }))}
        onChange={onChange}
      />
    </Menu>
  )
}
