import { Menu as BaseMenu } from '@base-ui/react/menu'
import { Check, ChevronRight, type LucideIcon } from 'lucide-react'
import {
  type FocusEventHandler,
  type ReactElement,
  type ReactNode,
  type RefObject,
  useRef,
} from 'react'

import { classNames } from '../classNames'
import { usedKeyboard } from '../focus'
import { Icon } from '../Icon'
import { POPUP_LABEL, POPUP_MOTION, POPUP_ROW, POPUP_SURFACE } from './popupStyles'

type Placement = {
  side?: 'top' | 'bottom' | 'left' | 'right'
  align?: 'start' | 'center' | 'end'
  wide?: boolean
}

type FocusTarget = RefObject<HTMLElement | null>

const focusWentElsewhere = (popup: HTMLElement | null): boolean => {
  const { activeElement, body } = document
  return activeElement !== null && activeElement !== body && popup?.contains(activeElement) !== true
}

function MenuPopup({
  side,
  align,
  wide = false,
  focusAfter,
  children,
}: Placement & { focusAfter?: FocusTarget; children: ReactNode }) {
  const popup = useRef<HTMLDivElement>(null)
  const nextFocus =
    focusAfter && (() => (focusWentElsewhere(popup.current) ? false : focusAfter.current))
  return (
    <BaseMenu.Portal>
      <BaseMenu.Positioner
        side={side}
        align={align}
        sideOffset={6}
        collisionPadding={8}
        collisionAvoidance={{ align: 'shift' }}
        className="z-50"
      >
        <BaseMenu.Popup
          ref={popup}
          finalFocus={nextFocus}
          className={classNames(
            POPUP_SURFACE,
            POPUP_MOTION,
            'max-h-(--available-height) min-w-52 overflow-y-auto p-1.5',
            wide ? 'w-(--anchor-width)' : 'max-w-80',
          )}
        >
          {children}
        </BaseMenu.Popup>
      </BaseMenu.Positioner>
    </BaseMenu.Portal>
  )
}

export function Menu({
  trigger,
  side = 'bottom',
  align = 'start',
  wide,
  focusAfter,
  children,
}: Placement & { trigger: ReactElement; focusAfter?: FocusTarget; children: ReactNode }) {
  return (
    <BaseMenu.Root modal={false}>
      <BaseMenu.Trigger render={trigger} />
      <MenuPopup side={side} align={align} wide={wide} focusAfter={focusAfter}>
        {children}
      </MenuPopup>
    </BaseMenu.Root>
  )
}

export function MenuItem({
  icon,
  leading,
  danger = false,
  disabled = false,
  current,
  detail,
  hint,
  onSelect,
  children,
}: {
  icon?: LucideIcon
  leading?: ReactNode
  danger?: boolean
  disabled?: boolean
  current?: boolean
  detail?: string
  hint?: string
  onSelect: () => void
  children: ReactNode
}) {
  return (
    <BaseMenu.Item
      disabled={disabled}
      title={hint}
      aria-current={current ? 'true' : undefined}
      onClick={onSelect}
      className={classNames(
        POPUP_ROW,
        danger && 'text-danger data-highlighted:bg-danger-soft',
        !danger && '[&>svg]:text-text-secondary',
      )}
    >
      {leading}
      {icon !== undefined && <Icon icon={icon} />}
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {detail !== undefined && <span className="text-meta text-text-tertiary">{detail}</span>}
      {current !== undefined && (
        <span className="grid size-4 shrink-0 place-items-center text-accent">
          {current && <Icon icon={Check} />}
        </span>
      )}
    </BaseMenu.Item>
  )
}

export function MenuLink({
  icon,
  href,
  onSelect,
  children,
}: {
  icon?: LucideIcon
  href: string
  onSelect?: () => void
  children: ReactNode
}) {
  return (
    <BaseMenu.LinkItem
      href={href}
      closeOnClick
      onClick={onSelect}
      className={classNames(POPUP_ROW, '[&>svg]:text-text-secondary')}
    >
      {icon !== undefined && <Icon icon={icon} />}
      <span className="min-w-0 flex-1 truncate">{children}</span>
    </BaseMenu.LinkItem>
  )
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return <div className={classNames(POPUP_LABEL, 'wrap-anywhere')}>{children}</div>
}

export function MenuSeparator() {
  return <BaseMenu.Separator className="mx-2.5 my-1.5 h-px bg-border" />
}

export function MenuToggle({
  icon,
  checked,
  onChange,
  children,
}: {
  icon?: LucideIcon
  checked: boolean
  onChange: (checked: boolean) => void
  children: ReactNode
}) {
  return (
    <BaseMenu.CheckboxItem
      checked={checked}
      onCheckedChange={onChange}
      className={classNames(POPUP_ROW, '[&>svg]:text-text-secondary')}
    >
      {icon !== undefined && <Icon icon={icon} />}
      <span className="min-w-0 flex-1 truncate">{children}</span>
      <BaseMenu.CheckboxItemIndicator className="text-accent">
        <Icon icon={Check} />
      </BaseMenu.CheckboxItemIndicator>
    </BaseMenu.CheckboxItem>
  )
}

type MenuChoice<Value extends string> = {
  value: Value
  label: string
  description?: string
  icon?: LucideIcon
  danger?: boolean
}

const startOnChecked: FocusEventHandler<HTMLElement> = ({ currentTarget, relatedTarget }) => {
  const menu = currentTarget.closest('[role="menu"]')
  const cameFromItem = relatedTarget !== menu && menu?.contains(relatedTarget) === true
  if (!cameFromItem && usedKeyboard())
    currentTarget.querySelector<HTMLElement>('[aria-checked="true"]')?.focus()
}

export function MenuChoices<Value extends string>({
  value,
  choices,
  onChange,
}: {
  value: Value | undefined
  choices: readonly MenuChoice<Value>[]
  onChange: (value: Value) => void
}) {
  return (
    <BaseMenu.RadioGroup
      onFocus={startOnChecked}
      value={value ?? ''}
      onValueChange={(next) => onChange(next as Value)}
    >
      {choices.map((choice) => (
        <BaseMenu.RadioItem
          key={choice.value}
          value={choice.value}
          closeOnClick
          className={classNames(POPUP_ROW, choice.danger === true && 'text-danger')}
        >
          {choice.icon !== undefined && <Icon icon={choice.icon} />}
          <span className="min-w-0 flex-1">
            <span className="block truncate">{choice.label}</span>
            {choice.description !== undefined && (
              <span className="block text-meta text-text-tertiary">{choice.description}</span>
            )}
          </span>
          <BaseMenu.RadioItemIndicator className="text-accent">
            <Icon icon={Check} />
          </BaseMenu.RadioItemIndicator>
        </BaseMenu.RadioItem>
      ))}
    </BaseMenu.RadioGroup>
  )
}

export function Submenu({
  icon,
  label,
  detail,
  children,
}: {
  icon?: LucideIcon
  label: string
  detail?: string
  children: ReactNode
}) {
  return (
    <BaseMenu.SubmenuRoot>
      <BaseMenu.SubmenuTrigger
        className={classNames(
          POPUP_ROW,
          'data-popup-open:bg-surface-selected [&>svg]:text-text-secondary',
        )}
      >
        {icon !== undefined && <Icon icon={icon} />}
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {detail !== undefined && <span className="text-meta text-text-tertiary">{detail}</span>}
        <Icon icon={ChevronRight} />
      </BaseMenu.SubmenuTrigger>
      <MenuPopup side="right" align="start">
        {children}
      </MenuPopup>
    </BaseMenu.SubmenuRoot>
  )
}
