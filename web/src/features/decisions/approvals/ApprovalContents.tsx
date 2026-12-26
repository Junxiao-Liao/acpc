import { type ReactNode, useMemo } from 'react'

import { STRINGS } from '../../../strings'
import { CommandBlock } from '../../conversation/steps/CommandBlock'
import { DiffFigure } from '../../conversation/steps/DiffView'
import { OutputBlock } from '../../conversation/steps/OutputBlock'
import type { ApprovalContent, ContentOf, LimitedText } from './approvalContent'
import { changeDiff } from './changeDiff'

const TEXT = STRINGS.chat.permission

const NOTE = 'text-note text-text-secondary wrap-anywhere'

function WithOmitted({ text, children }: { text: LimitedText; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      {children}
      {text.omitted > 0 && <p className={NOTE}>{TEXT.omittedCharacters(text.omitted)}</p>}
    </div>
  )
}

function Command({ command, folder }: { command: LimitedText; folder?: string }) {
  return (
    <WithOmitted text={command}>
      <CommandBlock command={command.text} whole />
      {folder !== undefined && <p className={NOTE}>{TEXT.inFolder(folder)}</p>}
    </WithOmitted>
  )
}

function Change({ item, folder }: { item: ContentOf<'change'>; folder?: string }) {
  const diff = useMemo(() => changeDiff(item), [item])
  return (
    <WithOmitted text={item.diff}>
      <DiffFigure diff={diff} folder={folder} whole />
    </WithOmitted>
  )
}

function Arguments({ fields }: { fields: LimitedText }) {
  return (
    <WithOmitted text={fields}>
      {fields.text !== '' && <OutputBlock label={STRINGS.steps.input} text={fields.text} whole />}
    </WithOmitted>
  )
}

const LongText = ({ text }: { text: LimitedText }) => (
  <WithOmitted text={text}>
    <p className="whitespace-pre-wrap wrap-anywhere">{text.text}</p>
  </WithOmitted>
)

const Place = ({ path, action }: ContentOf<'path'>) => (
  <p className="font-mono text-note wrap-anywhere">
    {action === undefined ? path : `${action} ${path}`}
  </p>
)

const itemKey = (item: ApprovalContent, index: number): string => `${item.type}-${index}`

function ContentItem({ item, folder }: { item: ApprovalContent; folder?: string }) {
  switch (item.type) {
    case 'command':
      return (
        <Command command={item.command} folder={item.folder === folder ? undefined : item.folder} />
      )
    case 'change':
      return <Change item={item} folder={folder} />
    case 'arguments':
      return <Arguments fields={item.fields} />
    case 'path':
      return <Place {...item} />
    case 'text':
      return <LongText text={item.text} />
    case 'more':
      return <p className={NOTE}>{TEXT.moreItems(item.items)}</p>
  }
}

export function ApprovalContents({
  content,
  address,
  folder,
}: {
  content: readonly ApprovalContent[]
  address?: string
  folder?: string
}) {
  return (
    <div className="flex flex-col gap-2">
      {address !== undefined && <OutputBlock label={STRINGS.steps.address} text={address} whole />}
      {content.map((item, index) => (
        <ContentItem key={itemKey(item, index)} item={item} folder={folder} />
      ))}
    </div>
  )
}
