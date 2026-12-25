import type { SessionConfigChoice } from '../../hosted/types'
import { PillButton } from '../../interface/actions/PillButton'
import { classNames } from '../../interface/classNames'
import { Menu, MenuChoices } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'

const DANGEROUS = /^(bypass|yolo|bypassPermissions|full-access|danger-full-access)$/i

const isDangerous = (mode: SessionConfigChoice | undefined) =>
  mode !== undefined && DANGEROUS.test(mode.value)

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
  const shown = modes.find(({ value }) => value === current) ?? modes[0]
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
          className={classNames('max-w-40 shrink', isDangerous(shown) && 'text-danger')}
        >
          {shown.name}
        </PillButton>
      }
    >
      <MenuChoices
        value={shown.value}
        choices={modes.map((mode) => ({
          value: mode.value,
          label: mode.name,
          description: mode.description,
          danger: isDangerous(mode),
        }))}
        onChange={onChange}
      />
    </Menu>
  )
}
