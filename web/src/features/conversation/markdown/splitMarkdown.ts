import { createMarkdownReader, type MarkdownItInstance } from './markdownConfig'

type Environment = NonNullable<Parameters<MarkdownItInstance['parse']>[1]>

export type References = Environment['references']

export type MarkdownBlocks = {
  source: string
  blocks: readonly string[]
  references: References
}

type Token = ReturnType<MarkdownItInstance['parse']>[number]

export const reader = createMarkdownReader()

const REFERENCE = /^ {0,3}\[[^\]\n]+\]:/m

const topLines = (tokens: readonly Token[]): number[] =>
  tokens.flatMap((token) =>
    token.level === 0 && token.nesting !== -1 && token.map !== null ? [token.map[0]] : [],
  )

function partsOf(source: string, environment: Environment): string[] {
  const starts = topLines(reader.parse(source, environment))
  if (starts.length < 2) return [source]
  const lines = source.split('\n')
  return starts.map((_, index) =>
    lines.slice(index === 0 ? 0 : starts[index], starts[index + 1]).join('\n'),
  )
}

export function splitMarkdown(source: string, previous?: MarkdownBlocks): MarkdownBlocks {
  const hasReferences = REFERENCE.test(source)
  const grows =
    previous !== undefined &&
    !hasReferences &&
    previous.blocks.length > 1 &&
    source.startsWith(previous.source)
  if (grows) {
    const kept = previous.blocks.slice(0, -1)
    const last = previous.blocks[previous.blocks.length - 1]
    const rest = last + source.slice(previous.source.length)
    return { source, blocks: [...kept, ...partsOf(rest, {})], references: undefined }
  }
  const environment: Environment = {}
  const blocks = partsOf(source, environment)
  return { source, blocks, references: hasReferences ? environment.references : undefined }
}
