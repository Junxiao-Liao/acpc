import { Square, SquareCheck } from 'lucide-react'
import { createElement, Fragment, type ReactNode } from 'react'

import { Icon } from '../../../interface/Icon'
import { ScrollArea } from '../../../interface/layout/ScrollArea'
import { STRINGS } from '../../../strings'
import { CodeBlock } from './CodeBlock'
import type { MarkdownItInstance } from './markdownConfig'
import { safeAddress } from './safeAddress'

type Token = ReturnType<MarkdownItInstance['parse']>[number]
type Parent = { token: Token | null; children: ReactNode[] }

export type AddedLeaves = Readonly<Record<string, (token: Token, key: string) => ReactNode>>

const TASK = /^\[([ xX])\] /

const TAGS = new Set([
  'p',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'ul',
  'ol',
  'li',
  'blockquote',
  'thead',
  'tbody',
  'tr',
  'th',
  'td',
  'strong',
  'em',
  's',
])

function Link({ address, children }: { address: string; children: ReactNode }) {
  const safe = safeAddress(address)
  if (safe === undefined) return <span title={address}>{children}</span>
  return (
    <a href={safe} target="_blank" rel="noopener noreferrer">
      {children}
    </a>
  )
}

function Task({ done }: { done: boolean }) {
  return (
    <span
      role="img"
      aria-label={done ? STRINGS.chat.markdown.done : STRINGS.chat.markdown.open}
      className={done ? 'task-mark text-accent' : 'task-mark text-text-tertiary'}
    >
      <Icon icon={done ? SquareCheck : Square} />
    </span>
  )
}

const alignment = (token: Token): string | undefined => {
  const align = /text-align:(\w+)/.exec(String(token.attrGet('style') ?? ''))?.[1]
  return align === undefined ? undefined : `align-${align}`
}

function markTask(tokens: readonly Token[], index: number) {
  const text = tokens[index + 2]
  const first = text?.children?.[0]
  if (tokens[index].type !== 'list_item_open' || tokens[index + 1]?.type !== 'paragraph_open')
    return
  const mark = first?.type === 'text' ? TASK.exec(first.content) : null
  if (mark === null || first === undefined) return
  tokens[index].meta = { task: true }
  text.meta = { done: mark[1] !== ' ' }
  first.content = first.content.replace(TASK, '')
}

function elementOf(token: Token, key: string, children: ReactNode[]): ReactNode {
  if (token.hidden) return <Fragment key={key}>{children}</Fragment>
  if (token.type === 'link_open')
    return (
      <Link key={key} address={String(token.attrGet('href') ?? '')}>
        {children}
      </Link>
    )
  if (token.type === 'table_open')
    return (
      <ScrollArea key={key} label={STRINGS.chat.markdown.table} className="markdown-table">
        <table>{children}</table>
      </ScrollArea>
    )
  if (!TAGS.has(token.tag)) return <Fragment key={key}>{children}</Fragment>
  const start = token.attrGet('start')
  return createElement(
    token.tag,
    {
      key,
      id: token.attrGet('id') ?? undefined,
      className: token.meta?.task === true ? 'task-item' : alignment(token),
      ...(token.tag === 'ol' && start !== null ? { start: Number(start) } : {}),
    },
    ...children,
  )
}

function inlineLeaf(token: Token, key: string): ReactNode {
  switch (token.type) {
    case 'code_inline':
      return <code key={key}>{token.content}</code>
    case 'softbreak':
      return '\n'
    case 'hardbreak':
      return <br key={key} />
    default:
      return token.content
  }
}

function inlineNodes(token: Token, key: string, added: AddedLeaves): ReactNode {
  const done: unknown = token.meta?.done
  return (
    <Fragment key={key}>
      {typeof done === 'boolean' && <Task done={done} />}
      {renderTokens(token.children ?? [], added)}
    </Fragment>
  )
}

function leafOf(token: Token, key: string, added: AddedLeaves): ReactNode {
  const own = added[token.type]
  if (own !== undefined) return own(token, key)
  if (token.type === 'inline') return inlineNodes(token, key, added)
  if (token.type === 'fence')
    return <CodeBlock key={key} text={token.content} language={token.info.trim().split(/\s/)[0]} />
  if (token.type === 'code_block') return <CodeBlock key={key} text={token.content} language="" />
  if (token.type === 'hr') return <hr key={key} />
  return inlineLeaf(token, key)
}

export function renderTokens(tokens: readonly Token[], added: AddedLeaves = {}): ReactNode[] {
  const open: Parent[] = [{ token: null, children: [] }]
  tokens.forEach((token, index) => {
    const parent = open[open.length - 1]
    if (token.nesting === 1) {
      markTask(tokens, index)
      open.push({ token, children: [] })
    } else if (token.nesting === -1 && open.length > 1) {
      open.pop()
      const outer = open[open.length - 1]
      if (parent.token !== null)
        outer.children.push(elementOf(parent.token, String(outer.children.length), parent.children))
    } else parent.children.push(leafOf(token, String(parent.children.length), added))
  })
  return open[0].children
}
