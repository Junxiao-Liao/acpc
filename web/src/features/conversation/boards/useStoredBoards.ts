import { useEffect, useState } from 'react'

import type { BoardContent, BoardContents } from './boardProjection'
import type { BoardSource, StoredBoard } from './boardTypes'

async function storedContent(
  source: BoardSource,
  { name, members }: StoredBoard,
): Promise<BoardContent> {
  const posts: BoardContent['posts'][number][] = []
  while (true) {
    const page = await source.read(name, posts.at(-1)?.number ?? 0)
    posts.push(...page.posts)
    if ((page.more ?? 0) === 0 || page.posts.length === 0) return { members, posts }
  }
}

async function loadStoredBoards(source: BoardSource): Promise<BoardContents> {
  const boards = await source.list()
  const contents = await Promise.all(
    boards.map(async (board) => [board.name, await storedContent(source, board)] as const),
  )
  return new Map(contents)
}

const missingNames = (stored: BoardContents | undefined, names: readonly string[]): string =>
  names.filter((name) => stored?.has(name) !== true).join('\n')

export function useStoredBoards(
  source: BoardSource | undefined,
  namesInEvents: readonly string[],
): BoardContents | undefined {
  const [stored, setStored] = useState<BoardContents>()
  const [loadedFrom, setLoadedFrom] = useState<BoardSource>()
  const missing = missingNames(stored, namesInEvents)
  const complete = loadedFrom === source && missing === ''
  const wanted = complete ? null : missing
  useEffect(() => {
    if (source === undefined || wanted === null) return
    let left = false
    void loadStoredBoards(source).then(
      (boards) => {
        if (left) return
        setStored(boards)
        setLoadedFrom(source)
      },
      () => {},
    )
    return () => {
      left = true
    }
  }, [source, wanted])
  return stored
}
