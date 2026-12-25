import { GhostIcon, Monitor, MoreHorizontal } from 'lucide-react'
import type { ReactNode } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { Menu } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import { routeAddress } from '../navigation/routes'
import type { ConversationEntry } from './conversationEntry'

const KIND_MARKS = {
  chat: null,
  temporary: { icon: GhostIcon, label: STRINGS.frame.temporary },
  session: { icon: Monitor, label: STRINGS.frame.session },
}

function RowMarks({ entry, kindShown }: { entry: ConversationEntry; kindShown: boolean }) {
  const mark = kindShown ? KIND_MARKS[entry.kind] : null
  return (
    <span className="flex shrink-0 items-center gap-2 text-text-tertiary">
      {mark !== null && (
        <>
          <Icon icon={mark.icon} className="size-3.5" />
          <span className="sr-only">{mark.label}</span>
        </>
      )}
      {entry.state !== undefined && (
        <StatusDot state={entry.state} label={STRINGS.frame.states[entry.state]} />
      )}
    </span>
  )
}

export function SidebarRow({
  entry,
  current,
  kindShown,
  menu,
  onSelect,
}: {
  entry: ConversationEntry
  current: boolean
  kindShown: boolean
  menu?: ReactNode
  onSelect?: () => void
}) {
  return (
    <ListRow
      title={entry.title}
      href={routeAddress(entry.route)}
      current={current}
      onSelect={onSelect}
      className="h-8.5 px-2.5 touch:h-11"
      trailing={
        <span
          className={classNames(
            'flex',
            menu !== undefined &&
              'not-touch:group-focus-within:hidden not-touch:group-hover:hidden group-has-data-popup-open:hidden',
          )}
        >
          <RowMarks entry={entry} kindShown={kindShown} />
        </span>
      }
      actions={
        menu !== undefined && (
          <span className="-mr-1.5 flex not-touch:sr-only not-touch:group-focus-within:not-sr-only not-touch:group-hover:not-sr-only group-has-data-popup-open:not-sr-only">
            <Menu
              align="end"
              trigger={
                <IconButton
                  icon={MoreHorizontal}
                  size="small"
                  label={STRINGS.frame.rowActions(entry.title)}
                />
              }
            >
              {menu}
            </Menu>
          </span>
        )
      }
    />
  )
}
