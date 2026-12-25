import { CheckCheck, PenLine, Search, TextSearch } from 'lucide-react'

import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { safeAddress } from '../markdown/safeAddress'
import { useWorkers } from '../workers/WorkersContext'
import { workerName } from '../workers/workerName'
import { pageTitle } from './researchText'
import type { Research, ResearchActivity } from './researchTypes'
import { researchWorker } from './researchWorkers'
import { SourceIcon } from './SourceIcon'
import { pathOf, siteOf } from './sources'

const TEXT = STRINGS.research

const STEP_ICONS = { write: PenLine, check: CheckCheck, repair: TextSearch }

function WorkerLink({ name, turnId }: { name: string; turnId: string }) {
  const { openWorker } = useConversationContext()
  const worker = researchWorker(useWorkers(), turnId, name)
  if (worker === undefined || openWorker === undefined) return workerName(name)
  return (
    <button
      type="button"
      onClick={() => openWorker(worker.id)}
      className="relative underline-offset-2 hover:text-text hover:underline touch:after:absolute touch:after:-inset-2"
    >
      {workerName(name)}
    </button>
  )
}

function PageName({ research, address }: { research: Research; address: string }) {
  const link = safeAddress(address)
  const name = pageTitle(research, address) ?? pathOf(address)
  if (link === undefined) return <span className="truncate">{name}</span>
  return (
    <a
      href={link}
      target="_blank"
      rel="noopener noreferrer"
      className="truncate underline-offset-2 hover:underline"
    >
      {name}
    </a>
  )
}

function activityParts(research: Research, { kind, text }: ResearchActivity) {
  if (kind === 'page')
    return {
      mark: <SourceIcon site={siteOf(text)} />,
      what: <PageName research={research} address={text} />,
      where: pageTitle(research, text) === undefined ? undefined : siteOf(text),
    }
  const icon = kind === 'search' ? Search : STEP_ICONS[kind]
  return {
    mark: (
      <span className="grid size-5 shrink-0 place-items-center">
        <Icon icon={icon} className="text-text-tertiary" />
      </span>
    ),
    what:
      kind === 'search' ? (
        <span className="wrap-anywhere">{STRINGS.steps.quoted(text)}</span>
      ) : (
        <span className="font-medium">{TEXT.steps[kind]}</span>
      ),
  }
}

function ActivityRow({ research, activity }: { research: Research; activity: ResearchActivity }) {
  const { mark, what, where } = activityParts(research, activity)
  const { worker } = activity
  return (
    <li className="flex min-h-10 items-center gap-3 py-1.5">
      {mark}
      <div className="flex min-w-0 flex-1 flex-col">
        {what}
        {(where !== undefined || worker !== undefined) && (
          <span className="truncate text-meta text-text-tertiary">
            {where}
            {where !== undefined && worker !== undefined && STRINGS.common.separators.dot}
            {worker !== undefined && <WorkerLink name={worker} turnId={research.turnId} />}
          </span>
        )}
      </div>
    </li>
  )
}

export function ActivityList({ research }: { research: Research }) {
  if (research.activity.length === 0)
    return <p className="px-4 py-10 text-center text-text-tertiary">{TEXT.nothingYet}</p>
  return (
    <ol className="flex flex-col px-4 py-2">
      {research.activity.map((activity) => (
        <ActivityRow key={activity.id} research={research} activity={activity} />
      ))}
    </ol>
  )
}
