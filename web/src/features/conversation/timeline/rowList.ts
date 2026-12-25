import type { SessionEvent } from '../types'
import type { Row, RowBody, RowOf } from './rows'

export type RowList = ReturnType<typeof createRowList>

export function createRowList() {
  let rows: Row[] = []
  let shared = false
  let openThought: string | null = null
  const indexes = new Map<string, number>()

  const writable = (): Row[] => {
    if (shared) rows = [...rows]
    shared = false
    return rows
  }

  const find = <Kind extends RowBody['kind']>(kind: Kind, key: string): RowOf<Kind> | undefined => {
    const row = rows[indexes.get(key) ?? -1]
    return row?.kind === kind ? (row as RowOf<Kind>) : undefined
  }

  const latest = <Kind extends RowBody['kind']>(
    kind: Kind,
    matches: (row: RowOf<Kind>) => boolean = () => true,
  ): RowOf<Kind> | undefined =>
    rows.findLast((row) => row.kind === kind && matches(row as RowOf<Kind>)) as
      | RowOf<Kind>
      | undefined

  const put = (key: string, seq: number, body: RowBody) => {
    const index = indexes.get(key)
    if (index !== undefined) {
      writable()[index] = { ...body, key, seq: rows[index].seq }
      return
    }
    indexes.set(key, rows.length)
    writable().push({ ...body, key, seq })
  }

  const remove = (key: string) => {
    const index = indexes.get(key)
    if (index === undefined) return
    writable().splice(index, 1)
    indexes.delete(key)
    for (const [other, position] of indexes) if (position > index) indexes.set(other, position - 1)
  }

  const endThought = (at: number | undefined) => {
    const row = openThought === null ? undefined : find('thought', openThought)
    openThought = null
    if (row !== undefined) put(row.key, row.seq, { ...row, ended: true, endedAt: at })
  }

  return {
    find,
    latest,
    put,
    remove,
    endThought,
    openThought: () => openThought,
    keepThoughtOpen: (key: string) => {
      openThought = key
    },
    add: (event: SessionEvent, body: RowBody) => {
      endThought(event.receivedAt)
      put(`${body.kind}:${event.seq}`, event.seq, body)
    },
    forEach: (visit: (row: Row) => void) => rows.forEach(visit),
    last: (): Row | undefined => rows[rows.length - 1],
    share: (): readonly Row[] => {
      shared = true
      return rows
    },
  }
}
