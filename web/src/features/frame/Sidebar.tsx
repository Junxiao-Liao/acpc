import { type LucideIcon, PanelLeftClose, PanelLeftOpen, X } from 'lucide-react'
import type { ReactNode } from 'react'

import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { KeyboardHint } from '../../interface/actions/KeyboardHint'
import { classNames } from '../../interface/classNames'
import { Badge } from '../../interface/feedback/Badge'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { Icon } from '../../interface/Icon'
import { Tooltip } from '../../interface/overlays/Tooltip'
import { STRINGS } from '../../strings'
import { type Route, routeAddress } from '../navigation/routes'
import { BrandMark } from './BrandMark'
import type { ConversationEntry, EntryGroup } from './conversationEntry'
import { SidebarRow } from './SidebarRow'

export type SidebarLayout =
  { kind: 'drawer'; close: () => void } | { kind: 'column' | 'rail'; toggle: () => void }

export type SidebarLink = {
  label: string
  icon: LucideIcon
  route?: Route
  onSelect?: () => void
  current?: boolean
  waiting?: number
  shortcut?: string
}

type SidebarProps = {
  layout: SidebarLayout
  links: readonly SidebarLink[]
  groups: readonly EntryGroup[] | null
  problem?: { text: string; retry: () => void }
  currentId: string | null
  rowMenu?: (entry: ConversationEntry) => ReactNode
  onOpenEntry?: (entry: ConversationEntry) => void
  older?: { loading: boolean; load: () => void }
  account: ReactNode
}

const LINK =
  'relative flex h-8.5 w-full items-center gap-2.5 rounded-control text-left transition-colors hover:bg-surface-hover aria-[current=page]:bg-surface-selected touch:h-11'

function NavigationLink({
  link,
  rail,
  onLeave,
}: {
  link: SidebarLink
  rail: boolean
  onLeave: () => void
}) {
  const waiting = link.waiting ?? 0
  const content = (
    <>
      <span className="relative flex">
        <Icon icon={link.icon} size="medium" className="text-text-secondary" />
        {rail && waiting > 0 && (
          <span className="absolute -top-1 -right-1 size-2 rounded-full bg-waiting ring-2 ring-sidebar" />
        )}
      </span>
      <span className={rail ? 'sr-only' : 'min-w-0 flex-1 truncate'}>{link.label}</span>
      {!rail && link.shortcut !== undefined && (
        <span
          aria-hidden="true"
          className="opacity-0 transition-opacity group-hover/link:opacity-100"
        >
          <KeyboardHint keys={link.shortcut} />
        </span>
      )}
      {waiting > 0 && (
        <>
          {rail ? (
            <span className="sr-only">{waiting}</span>
          ) : (
            <Badge tone="warning">{waiting}</Badge>
          )}
          <span className="sr-only">{STRINGS.frame.states.waiting}</span>
        </>
      )}
    </>
  )
  const className = classNames(LINK, 'group/link', rail ? 'justify-center' : 'px-2.5')
  const element =
    link.route === undefined ? (
      <button
        type="button"
        className={className}
        onClick={() => {
          onLeave()
          link.onSelect?.()
        }}
      >
        {content}
      </button>
    ) : (
      <a
        href={routeAddress(link.route)}
        aria-current={link.current === true ? 'page' : undefined}
        className={className}
        onClick={onLeave}
      >
        {content}
      </a>
    )
  return rail ? (
    <Tooltip label={link.label} shortcut={link.shortcut} side="right">
      {element}
    </Tooltip>
  ) : (
    element
  )
}

function SidebarTop({ layout }: { layout: SidebarLayout }) {
  if (layout.kind === 'rail')
    return (
      <div className="flex h-13 shrink-0 items-center justify-center">
        <IconButton
          icon={PanelLeftOpen}
          label={STRINGS.frame.openSidebar}
          onClick={layout.toggle}
        />
      </div>
    )
  return (
    <div className="flex h-13 shrink-0 items-center gap-2 pr-2 pl-4">
      <BrandMark />
      <span className="flex-1 text-[1.0625rem] font-semibold tracking-tight">
        {STRINGS.common.brand}
      </span>
      {layout.kind === 'drawer' ? (
        <IconButton icon={X} label={STRINGS.common.actions.close} onClick={layout.close} />
      ) : (
        <IconButton
          icon={PanelLeftClose}
          label={STRINGS.frame.closeSidebar}
          onClick={layout.toggle}
        />
      )}
    </div>
  )
}

function LoadingRows() {
  return (
    <div role="status" className="flex flex-col gap-4 px-2.5 pt-6">
      <span className="sr-only">{STRINGS.frame.loading}</span>
      {['w-4/5', 'w-3/5', 'w-11/12', 'w-2/3', 'w-3/4'].map((width) => (
        <Skeleton key={width} className={`h-3.5 ${width}`} />
      ))}
    </div>
  )
}

function LoadingProblem({ text, retry }: { text: string; retry: () => void }) {
  return (
    <div className="flex flex-col items-start gap-2.5 px-2.5 pt-6 text-text-secondary">
      <p>{text}</p>
      <Button size="small" onClick={retry}>
        {STRINGS.common.actions.retry}
      </Button>
    </div>
  )
}

export function Sidebar({
  layout,
  links,
  groups,
  problem,
  currentId,
  rowMenu,
  onOpenEntry,
  older,
  account,
}: SidebarProps) {
  const rail = layout.kind === 'rail'
  const kindShown =
    new Set(groups?.flatMap(({ entries }) => entries.map(({ kind }) => kind))).size > 1
  const onLeave = layout.kind === 'drawer' ? layout.close : () => {}
  return (
    <aside
      aria-label={STRINGS.frame.sidebar}
      className={classNames(
        'flex h-full min-h-0 shrink-0 flex-col bg-sidebar',
        layout.kind !== 'drawer' && 'border-r border-border',
        layout.kind === 'column' && 'w-68',
        rail && 'w-13',
      )}
    >
      <SidebarTop layout={layout} />
      <nav aria-label={STRINGS.frame.pages} className="flex shrink-0 flex-col px-2">
        {links.map((link) => (
          <NavigationLink key={link.label} link={link} rail={rail} onLeave={onLeave} />
        ))}
      </nav>
      {rail ? (
        <div className="flex-1" />
      ) : (
        <nav
          aria-label={STRINGS.frame.conversations}
          className="min-h-0 flex-1 overflow-y-auto px-2 pt-1 pb-4"
        >
          {groups === null &&
            (problem === undefined ? <LoadingRows /> : <LoadingProblem {...problem} />)}
          {groups?.map((group) => (
            <section key={group.label} aria-label={group.label} className="pt-4">
              <h2 className="px-2.5 pb-1 text-note font-medium text-text-tertiary">
                {group.label}
              </h2>
              {group.entries.map((entry) => (
                <SidebarRow
                  key={`${group.label}-${entry.id}`}
                  entry={entry}
                  current={entry.id === currentId}
                  kindShown={kindShown}
                  menu={rowMenu?.(entry)}
                  onSelect={() => {
                    onLeave()
                    onOpenEntry?.(entry)
                  }}
                />
              ))}
            </section>
          ))}
          {older !== undefined && (
            <Button
              variant="ghost"
              size="small"
              working={older.loading}
              onClick={older.load}
              className="mt-3 w-full"
            >
              {STRINGS.frame.older}
            </Button>
          )}
        </nav>
      )}
      <div className={classNames('shrink-0 border-t border-border p-2', rail && 'flex flex-col')}>
        {account}
      </div>
    </aside>
  )
}
