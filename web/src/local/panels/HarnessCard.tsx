import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import { formatCommandLine } from './harnessFormHelpers'

type HarnessCardProps = {
  item: Harness
  busy: boolean
  busyAction: string | null
  probeConfigured: (item: Harness) => Promise<void>
  loadForEdit: (item: Harness) => void
  removeHarness: (id: string) => Promise<void>
}

export function HarnessCard({
  item,
  busy,
  busyAction,
  probeConfigured,
  loadForEdit,
  removeHarness,
}: HarnessCardProps) {
  return (
    <li className="panel-header-row">
      <span>
        <strong>{item.id}</strong> <code>{formatCommandLine(item.command, item.args)}</code>{' '}
        <span className="badge-inline">
          {item.default_model
            ? STRINGS.settings.harnesses.modelBadge(item.default_model)
            : STRINGS.settings.harnesses.agentDefault}
        </span>
        {item.models && item.models.length > 0 && (
          <span className="muted-inline">
            {STRINGS.settings.harnesses.modelCountSuffix(item.models.length)}
          </span>
        )}
        {item.consumer_subscription && (
          <span className="muted-inline">{STRINGS.settings.harnesses.consumerSub}</span>
        )}
      </span>
      <span className="secret-tools">
        <button
          type="button"
          className="quiet-button"
          disabled={busy}
          onClick={() => void probeConfigured(item)}
        >
          {busyAction === `probe:${item.id}`
            ? STRINGS.settings.harnesses.probing
            : STRINGS.settings.harnesses.testProbe}
        </button>
        <button
          type="button"
          className="quiet-button"
          disabled={busy}
          onClick={() => loadForEdit(item)}
        >
          {STRINGS.common.actions.edit}
        </button>
        <button
          type="button"
          className="quiet-button"
          disabled={busy}
          onClick={() => void removeHarness(item.id)}
        >
          {STRINGS.common.actions.remove}
        </button>
      </span>
    </li>
  )
}
