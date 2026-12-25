import { ArrowLeftRight, Info, Play, Smartphone, Square } from 'lucide-react'

import { Button } from '../../interface/actions/Button'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { Menu, MenuItem, MenuSeparator, Submenu } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import type { useLocalConversationView } from './useLocalConversationView'

type LocalConversation = ReturnType<typeof useLocalConversationView>

export function LocalConversationMenu({
  view,
  active,
  busy,
  harness,
  harnesses,
  onResume,
  onRelease,
}: {
  view: LocalConversation
  active: boolean
  busy: boolean
  harness: string | undefined
  harnesses: Harness[]
  onResume: () => void
  onRelease: () => void
}) {
  const others = harnesses.filter(({ id }) => id !== harness)
  const blocked = busy || view.actions.actionBusy
  return (
    <>
      <MenuItem icon={Info} onSelect={view.panel.toggleDetails}>
        {STRINGS.chat.details.title}
      </MenuItem>
      {active && others.length > 0 && (
        <Submenu icon={ArrowLeftRight} label={STRINGS.works.localConversation.switchHarness}>
          {others.map(({ id }) => (
            <MenuItem
              key={id}
              disabled={blocked}
              onSelect={() => void view.actions.switchHarness(id)}
            >
              {id}
            </MenuItem>
          ))}
        </Submenu>
      )}
      <MenuSeparator />
      {active ? (
        <MenuItem icon={Square} disabled={busy} onSelect={onRelease}>
          {STRINGS.works.localConversation.stopSession}
        </MenuItem>
      ) : (
        <MenuItem icon={Play} disabled={busy} onSelect={onResume}>
          {STRINGS.works.localConversation.resume}
        </MenuItem>
      )}
    </>
  )
}

export function RemoteControlButton({ view }: { view: LocalConversation }) {
  if (!view.bridged)
    return (
      <Button
        variant="ghost"
        size="small"
        icon={Smartphone}
        disabled={view.actions.actionBusy}
        onClick={() => view.setShowBridge(true)}
      >
        <span className="max-md:sr-only">{STRINGS.works.localConversation.remoteControl}</span>
      </Button>
    )
  return (
    <Menu
      align="end"
      trigger={
        <Button variant="ghost" size="small" icon={Smartphone}>
          <span className="max-md:sr-only">{STRINGS.works.localConversation.remoteControlOn}</span>
          <StatusDot state="online" />
        </Button>
      }
    >
      <MenuItem icon={Square} onSelect={() => void view.actions.disconnectBridge()}>
        {STRINGS.works.localConversation.stopRemoteControl}
      </MenuItem>
    </Menu>
  )
}
