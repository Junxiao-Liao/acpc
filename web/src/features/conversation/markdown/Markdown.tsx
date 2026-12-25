import { memo, useMemo, useRef } from 'react'

import { classNames } from '../../../interface/classNames'
import { BlockGrowsContext } from './CodeBlock'
import { growingTokens } from './growingMarkdown'
import { renderTokens } from './renderTokens'
import { type MarkdownBlocks, type References, reader, splitMarkdown } from './splitMarkdown'

const MarkdownBlock = memo(function MarkdownBlock({
  source,
  references,
  growing,
}: {
  source: string
  references: References
  growing: boolean
}) {
  const content = useMemo(
    () =>
      renderTokens(
        growing ? growingTokens(source, references) : reader.parse(source, { references }),
      ),
    [source, references, growing],
  )
  return <BlockGrowsContext value={growing}>{content}</BlockGrowsContext>
})

export const Markdown = memo(function Markdown({
  source,
  growing = false,
  quiet = false,
}: {
  source: string
  growing?: boolean
  quiet?: boolean
}) {
  const previous = useRef<MarkdownBlocks | undefined>(undefined)
  const split = useMemo(() => splitMarkdown(source, previous.current), [source])
  previous.current = split
  return (
    <div className={classNames('markdown-body', quiet && 'markdown-quiet')}>
      {split.blocks.map((block, index) => (
        <MarkdownBlock
          key={`block-${String(index)}`}
          source={block}
          references={split.references}
          growing={growing && index === split.blocks.length - 1}
        />
      ))}
    </div>
  )
})
