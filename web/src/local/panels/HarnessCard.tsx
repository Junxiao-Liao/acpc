import { Ellipsis, Pencil, Trash2 } from 'lucide-react'

import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { Menu, MenuItem } from '../../interface/overlays/Menu'
import { joinParts, STRINGS } from '../../strings'
import type { Harness } from '../api'
import { formatCommandLine } from './harnessFormHelpers'

export function HarnessCard({
  item,
  busy,
  busyAction,
  probeConfigured,
  loadForEdit,
  removeHarness,
  onSignIn,
}: {
  item: Harness
  busy: boolean
  busyAction: string | null
  probeConfigured: (item: Harness) => Promise<void>
  loadForEdit: (item: Harness) => void
  removeHarness: (id: string) => Promise<void>
  onSignIn: () => void
}) {
  return (
    <li className="flex min-h-15 items-center gap-2 border-b border-border py-2.5 last:border-0">
      <div className="min-w-0 flex-1">
        <p className="font-medium wrap-anywhere">{item.id}</p>
        <p className="text-meta text-text-secondary wrap-anywhere">
          {joinParts([
            formatCommandLine(item.command, item.args),
            item.default_model,
            STRINGS.settings.harnesses.modelCount(item.models?.length ?? 0),
            item.consumer_subscription && STRINGS.settings.harnesses.consumerSubscription,
          ])}
        </p>
      </div>
      {item.login !== null && (
        <Button size="small" disabled={busy} onClick={onSignIn}>
          {STRINGS.settings.login.signIn}
        </Button>
      )}
      <Button
        size="small"
        disabled={busy}
        working={busyAction === `probe:${item.id}`}
        onClick={() => void probeConfigured(item)}
      >
        {STRINGS.settings.harnesses.test}
      </Button>
      <Menu
        align="end"
        trigger={<IconButton icon={Ellipsis} label={STRINGS.frame.rowActions(item.id)} />}
      >
        <MenuItem icon={Pencil} disabled={busy} onSelect={() => loadForEdit(item)}>
          {STRINGS.common.actions.edit}
        </MenuItem>
        <MenuItem icon={Trash2} danger disabled={busy} onSelect={() => void removeHarness(item.id)}>
          {STRINGS.common.actions.remove}
        </MenuItem>
      </Menu>
    </li>
  )
}
