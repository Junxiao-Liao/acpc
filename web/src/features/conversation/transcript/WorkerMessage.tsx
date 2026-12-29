import { MessageSquareReply } from 'lucide-react'
import { memo, useState } from 'react'

import { STRINGS } from '../../../strings'
import { Markdown } from '../markdown/Markdown'
import { RowButton } from '../steps/RowButton'
import type { RowOf } from '../timeline/rows'
import { workerName } from '../workers/workerName'

const OWN_NAME_AND_END = /^worker '[^']*' (?:cancelled|failed): /

const firstLine = (text: string): string =>
  text
    .replace(OWN_NAME_AND_END, '')
    .split('\n')
    .find((line) => line.trim() !== '') ?? ''

export const WorkerMessage = memo(function WorkerMessage({
  row,
}: {
  row: RowOf<'worker_message'>
}) {
  const [open, setOpen] = useState(false)
  const failed = row.status === 'failed'
  const endedBadly = failed || row.status === 'cancelled'
  return (
    <div>
      <RowButton
        icon={MessageSquareReply}
        open={open}
        onToggle={() => setOpen(!open)}
        failed={failed}
        result={
          endedBadly ? (
            <span className={failed ? 'text-danger' : undefined}>
              {STRINGS.common.status[row.status]}
            </span>
          ) : undefined
        }
      >
        <span className="font-medium text-text">{workerName(row.name)}</span>
        {!open && `${STRINGS.common.separators.colon}${firstLine(row.text)}`}
      </RowButton>
      {open && (
        <div className="pt-1 pb-2 pl-6.5 text-text-secondary">
          <Markdown source={row.text} growing={false} quiet />
        </div>
      )}
    </div>
  )
})
