import { Lightbulb, ShieldCheck, ShieldX } from 'lucide-react'
import { memo, useMemo } from 'react'

import { classNames } from '../../../interface/classNames'
import { joinParts, STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { fileDiff } from '../changes/lineDiff'
import { Markdown } from '../markdown/Markdown'
import type { RowOf } from '../timeline/rows'
import { callFailed, type ToolCall } from '../timeline/toolCall'
import { askerName } from '../workers/workerName'
import { withoutFolder } from './callDetails'
import { ImagePreviewStrip } from './ImagePreviewStrip'
import { LineCounts } from './LineCounts'
import { RowButton } from './RowButton'
import { hasStepDetail, headingIsWhole, StepDetail, showsImagesUnderHeading } from './StepDetail'
import { STEP_ICONS } from './stepIcons'
import { durationText, secondsBetween, stepText } from './stepText'
import { shownTool } from './toolNames'

const DETAIL = 'pt-1 pb-2 pl-6.5'

function StepResult({ call }: { call: ToolCall }) {
  const counts = useMemo(
    () =>
      call.changes.map(fileDiff).reduce(
        (total, diff) => ({
          added: total.added + diff.added,
          removed: total.removed + diff.removed,
        }),
        { added: 0, removed: 0 },
      ),
    [call.changes],
  )
  const failed = callFailed(call)
  const exit = call.exitCode === undefined || call.exitCode === 0 ? undefined : call.exitCode
  return (
    <>
      {failed ? (
        <span className="text-danger">
          {exit === undefined ? STRINGS.steps.failed : STRINGS.steps.exitCode(exit)}
        </span>
      ) : (
        <LineCounts {...counts} />
      )}
      {call.status === 'stopped' && <span>{STRINGS.steps.stopped}</span>}
      {call.status === 'waiting' && <span>{STRINGS.steps.waiting}</span>}
      <span>{durationText(secondsBetween(call.startedAt, call.endedAt))}</span>
    </>
  )
}

export function StepLabel({ call }: { call: ToolCall }) {
  const { folder } = useConversationContext()
  const { verb, object, code } = stepText(call, folder)
  return (
    <>
      {verb !== '' && `${verb} `}
      <span className={classNames(code && 'font-mono text-meta')}>{object}</span>
    </>
  )
}

export const ToolStepRow = memo(function ToolStepRow({
  row,
  working,
  open,
  onToggle,
}: {
  row: RowOf<'tool'>
  working: boolean
  open: boolean
  onToggle: (key: string) => void
}) {
  const { call } = row
  const { folder } = useConversationContext()
  const detailed = hasStepDetail(call, folder)
  return (
    <li className="min-w-0" data-step={call.id}>
      <RowButton
        icon={STEP_ICONS[stepText(call, folder).kind]}
        open={open}
        onToggle={() => onToggle(row.key)}
        hasDetail={detailed}
        wraps={headingIsWhole(call)}
        failed={callFailed(call)}
        working={working}
        result={<StepResult call={call} />}
      >
        <StepLabel call={call} />
      </RowButton>
      {showsImagesUnderHeading(call) && (
        <div className="pl-6.5">
          <ImagePreviewStrip images={call.images} />
        </div>
      )}
      {open && detailed && (
        <div className={DETAIL}>
          <StepDetail call={call} />
        </div>
      )}
    </li>
  )
})

export const ThoughtStepRow = memo(function ThoughtStepRow({
  row,
  working,
  open,
  onToggle,
}: {
  row: RowOf<'thought'>
  working: boolean
  open: boolean
  onToggle: (key: string) => void
}) {
  const seconds = secondsBetween(row.startedAt, row.endedAt)
  const done =
    seconds < 1 ? STRINGS.steps.thought : STRINGS.steps.thoughtFor(STRINGS.steps.duration(seconds))
  return (
    <li className="min-w-0">
      <RowButton icon={Lightbulb} open={open} onToggle={() => onToggle(row.key)} working={working}>
        {working ? STRINGS.steps.thinking : done}
      </RowButton>
      {open && (
        <div className={classNames(DETAIL, 'text-text-secondary')}>
          <Markdown source={row.text} growing={!row.ended} quiet />
        </div>
      )}
    </li>
  )
})

export const DecisionStepRow = memo(function DecisionStepRow({
  row,
  open,
  onToggle,
}: {
  row: RowOf<'decision'>
  open: boolean
  onToggle: (key: string) => void
}) {
  const { folder } = useConversationContext()
  const allowed = !['deny', 'cancel'].includes(row.decision)
  return (
    <li className="min-w-0">
      <RowButton
        icon={allowed ? ShieldCheck : ShieldX}
        open={open}
        onToggle={() => onToggle(row.key)}
        hasDetail={false}
        wraps
        result={row.origin === undefined ? undefined : askerName(row.origin)}
      >
        {joinParts(
          [STRINGS.steps.decisions[row.decision], withoutFolder(shownTool(row.subject), folder)],
          STRINGS.common.separators.colon,
        )}
      </RowButton>
    </li>
  )
})
