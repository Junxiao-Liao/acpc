import {
  ChevronsUpDown,
  LogOut,
  type LucideIcon,
  Monitor,
  Moon,
  Settings,
  Sun,
  SunMoon,
} from 'lucide-react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import {
  Menu,
  MenuChoices,
  MenuItem,
  MenuLabel,
  MenuLink,
  MenuSeparator,
  MenuToggle,
  Submenu,
} from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import type { ThemeChoice } from '../appearance/theme'
import { routeAddress } from '../navigation/routes'

const APPEARANCES = [
  { value: 'auto', label: STRINGS.settings.theme.auto, icon: Monitor },
  { value: 'light', label: STRINGS.settings.theme.light, icon: Sun },
  { value: 'dark', label: STRINGS.settings.theme.dark, icon: Moon },
] as const

export function AccountMenu({
  name,
  detail,
  mark,
  rail,
  theme,
  onTheme,
  notifications,
  onSignOut,
  onLeave,
}: {
  name: string
  detail?: string
  mark: string | LucideIcon
  rail: boolean
  theme: ThemeChoice
  onTheme: (choice: ThemeChoice) => void
  notifications?: { icon: LucideIcon; on: boolean; toggle: () => void }
  onSignOut?: () => void
  onLeave?: () => void
}) {
  return (
    <Menu
      side="top"
      align="start"
      wide={!rail}
      trigger={
        <button
          type="button"
          className={classNames(
            'flex h-10 w-full items-center gap-2.5 rounded-control text-left transition-colors hover:bg-surface-hover data-popup-open:bg-surface-hover touch:h-12',
            rail ? 'justify-center' : 'px-1.5',
          )}
        >
          <span className="sr-only">{STRINGS.frame.account}</span>
          <span
            aria-hidden="true"
            className="flex size-7 shrink-0 items-center justify-center rounded-full bg-accent-soft text-note font-semibold text-accent"
          >
            {typeof mark === 'string' ? mark : <Icon icon={mark} />}
          </span>
          {rail ? (
            <span className="sr-only">{name}</span>
          ) : (
            <>
              <span className="min-w-0 flex-1 truncate">{name}</span>
              <Icon icon={ChevronsUpDown} className="text-text-tertiary" />
            </>
          )}
        </button>
      }
    >
      <MenuLabel>{detail ?? name}</MenuLabel>
      <MenuLink
        icon={Settings}
        href={routeAddress({ page: 'settings', section: null })}
        onSelect={onLeave}
      >
        {STRINGS.settings.title}
      </MenuLink>
      <Submenu icon={SunMoon} label={STRINGS.settings.theme.theme}>
        <MenuChoices value={theme} choices={APPEARANCES} onChange={onTheme} />
      </Submenu>
      {notifications !== undefined && (
        <MenuToggle
          icon={notifications.icon}
          checked={notifications.on}
          onChange={notifications.toggle}
        >
          {STRINGS.settings.notifications.title}
        </MenuToggle>
      )}
      {onSignOut !== undefined && (
        <>
          <MenuSeparator />
          <MenuItem icon={LogOut} onSelect={onSignOut}>
            {STRINGS.works.sidebar.signOut}
          </MenuItem>
        </>
      )}
    </Menu>
  )
}
