import { memo, useMemo, useRef } from 'react'

import { classNames } from '../../../interface/classNames'
import { BlockGrowsContext } from './CodeBlock'
import { renderTokens } from './renderTokens'
import { type MarkdownBlocks, type References, reader, splitMarkdown } from './splitMarkdown'

const MarkdownBlock = memo(function MarkdownBlock({
  source,
  references,
}: {
  source: string
  references: References
}) {
  return useMemo(() => renderTokens(reader.parse(source, { references })), [source, references])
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
        <BlockGrowsContext
          key={`block-${String(index)}`}
          value={growing && index === split.blocks.length - 1}
        >
          <MarkdownBlock source={block} references={split.references} />
        </BlockGrowsContext>
      ))}
    </div>
  )
})
