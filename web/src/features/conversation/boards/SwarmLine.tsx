import { BoardRow } from './BoardRow'
import { useBoards } from './BoardsContext'
import { boardTitle } from './boardText'

export function SwarmLine({ name }: { name: string }) {
  const board = useBoards().find((known) => known.name === name)
  if (board === undefined) return null
  return (
    <section
      aria-label={boardTitle(name)}
      className="rounded-card border border-border bg-surface p-1.5"
    >
      <BoardRow board={board} />
    </section>
  )
}
