import { type ReactNode, useMemo } from 'react'

import { STRINGS } from '../../../strings'
import { CommandBlock } from '../../conversation/steps/CommandBlock'
import { DiffFigure } from '../../conversation/steps/DiffView'
import { OutputBlock } from '../../conversation/steps/OutputBlock'
import type { ApprovalContent, ContentOf, LimitedText } from './approvalContent'
import { changeDiff } from './changeDiff'

const TEXT = STRINGS.chat.permission

const NOTE = 'text-note text-text-secondary wrap-anywhere'

function StartAndEnd({
  text,
  children,
}: {
  text: LimitedText
  children: (part: string, isEnd: boolean) => ReactNode
}) {
  return (
    <div className="flex flex-col gap-1">
      {text.text !== '' && children(text.text, false)}
      {text.omitted > 0 && <p className={NOTE}>{TEXT.omittedCharacters(text.omitted)}</p>}
      {text.end !== '' && children(text.end, true)}
    </div>
  )
}

function Command({ command, folder }: { command: LimitedText; folder?: string }) {
  return (
    <>
      <StartAndEnd text={command}>
        {(part, isEnd) =>
          isEnd ? (
            <OutputBlock label={STRINGS.steps.command} text={part} whole />
          ) : (
            <CommandBlock command={part} whole />
          )
        }
      </StartAndEnd>
      {folder !== undefined && <p className={NOTE}>{TEXT.inFolder(folder)}</p>}
    </>
  )
}

function Change({ item, folder }: { item: ContentOf<'change'>; folder?: string }) {
  const diff = useMemo(() => changeDiff(item), [item])
  return <DiffFigure diff={diff} folder={folder} whole />
}

function Arguments({ fields }: { fields: LimitedText }) {
  return (
    <StartAndEnd text={fields}>
      {(part) => <OutputBlock label={STRINGS.steps.input} text={part} whole />}
    </StartAndEnd>
  )
}

const LongText = ({ text }: { text: LimitedText }) => (
  <StartAndEnd text={text}>
    {(part) => <p className="whitespace-pre-wrap wrap-anywhere">{part}</p>}
  </StartAndEnd>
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
