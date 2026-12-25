import { ArrowLeftRight, Info, Play } from 'lucide-react'

import { harnessName } from '../../features/models/agentNames'
import { MenuItem, MenuSeparator, Submenu } from '../../interface/overlays/Menu'
import { StopIcon } from '../../interface/StopIcon'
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
              {harnessName(id)}
            </MenuItem>
          ))}
        </Submenu>
      )}
      <MenuSeparator />
      {active ? (
        <MenuItem icon={StopIcon} disabled={busy} onSelect={onRelease}>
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
