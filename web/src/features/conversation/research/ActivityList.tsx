import { CheckCheck, PenLine, Search, TextSearch } from 'lucide-react'
import type { ReactNode } from 'react'

import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { safeAddress } from '../markdown/safeAddress'
import { useWorkers } from '../workers/WorkersContext'
import { pageTitle } from './researchText'
import type { Research, ResearchActivity } from './researchTypes'
import { researchWorker } from './researchWorkers'
import { SourceIcon } from './SourceIcon'
import { pathOf, siteOf } from './sources'

const TEXT = STRINGS.research

const STEP_ICONS = { write: PenLine, check: CheckCheck, repair: TextSearch }

function Mark({ children }: { children: ReactNode }) {
  return <span className="grid size-5 shrink-0 place-items-center">{children}</span>
}

function PageVisit({ research, address }: { research: Research; address: string }) {
  const title = pageTitle(research, address)
  const link = safeAddress(address)
  const name = title ?? pathOf(address)
  return (
    <>
      <SourceIcon site={siteOf(address)} />
      <span className="flex min-w-0 flex-1 flex-col">
        {link === undefined ? (
          <span className="truncate">{name}</span>
        ) : (
          <a
            href={link}
            target="_blank"
            rel="noopener noreferrer"
            className="truncate underline-offset-2 hover:underline"
          >
            {name}
          </a>
        )}
        {title !== undefined && (
          <span className="truncate text-meta text-text-tertiary">{siteOf(address)}</span>
        )}
      </span>
    </>
  )
}

function ActivityContent({
  research,
  activity,
}: {
  research: Research
  activity: ResearchActivity
}) {
  if (activity.kind === 'page') return <PageVisit research={research} address={activity.text} />
  if (activity.kind === 'search')
    return (
      <>
        <Mark>
          <Icon icon={Search} className="text-text-tertiary" />
        </Mark>
        <span className="min-w-0 flex-1 wrap-anywhere">{STRINGS.steps.quoted(activity.text)}</span>
      </>
    )
  return (
    <>
      <Mark>
        <Icon icon={STEP_ICONS[activity.kind]} className="text-text-tertiary" />
      </Mark>
      <span className="min-w-0 flex-1 font-medium">{TEXT.steps[activity.kind]}</span>
    </>
  )
}

function WorkerName({ name, turnId }: { name: string; turnId: string }) {
  const { openWorker } = useConversationContext()
  const worker = researchWorker(useWorkers(), turnId, name)
  const style = 'max-w-32 shrink-0 truncate text-meta text-text-tertiary'
  if (worker === undefined || openWorker === undefined) return <span className={style}>{name}</span>
  return (
    <button
      type="button"
      onClick={() => openWorker(worker.id)}
      className={`${style} underline-offset-2 hover:text-text hover:underline touch:min-h-11`}
    >
      {name}
    </button>
  )
}

export function ActivityList({ research }: { research: Research }) {
  if (research.activity.length === 0)
    return <p className="px-4 py-10 text-center text-text-tertiary">{TEXT.nothingYet}</p>
  return (
    <ol className="flex flex-col px-4 py-2">
      {research.activity.map((activity) => (
        <li key={activity.id} className="flex min-h-10 items-center gap-3 py-1.5">
          <ActivityContent research={research} activity={activity} />
          {activity.worker !== undefined && (
            <WorkerName name={activity.worker} turnId={research.turnId} />
          )}
        </li>
      ))}
    </ol>
  )
}
