import type { DotState } from '../../../interface/feedback/StatusDot'
import { joinParts, STRINGS } from '../../../strings'
import { type WorkerNode, type WorkerUsage, workerActive, workerAsks, workerName } from '../workers'
import { LEAD_ON_BOARD, type SharedBoard, USER_ON_BOARD } from './boardTypes'

const TEXT = STRINGS.boards
const NUMBERED_SWARM = /^swarm(?:-(.+))?$/

type Workers = ReadonlyMap<string, WorkerNode>

export function boardTitle(name: string): string {
  const swarm = NUMBERED_SWARM.exec(name)
  if (swarm === null) return TEXT.named(name)
  return swarm[1] === undefined ? TEXT.name : TEXT.named(swarm[1])
}

export function memberName(workers: Workers, member: string): string {
  if (member === LEAD_ON_BOARD) return TEXT.lead
  if (member === USER_ON_BOARD) return TEXT.you
  return workers.get(member)?.title ?? workerName(member)
}

export const postCount = ({ posts }: SharedBoard): string => TEXT.posts(posts.length)

export const boardCounts = (board: SharedBoard): string =>
  joinParts([TEXT.workers(board.workers.length), postCount(board)])

const workersOf = (workers: Workers, board: SharedBoard): WorkerNode[] =>
  board.workers.flatMap((id) => workers.get(id) ?? [])

export function boardState(workers: Workers, board: SharedBoard): DotState | null {
  const members = workersOf(workers, board)
  if (members.some(workerAsks)) return 'waiting'
  if (members.some(workerActive)) return 'working'
  if (members.length > 0 && members.every(({ status }) => status === 'failed')) return 'failed'
  return null
}

function costsOf(usages: readonly WorkerUsage[]): string[] {
  const anyUnknown = usages.some(
    ({ used, costAmount }) => used !== undefined && costAmount === undefined,
  )
  const known = usages.filter(({ costAmount }) => costAmount !== undefined)
  const currencies = [...new Set(known.map(({ costCurrency }) => costCurrency))].sort()
  return currencies.map((currency) => {
    const own = known.filter(({ costCurrency }) => costCurrency === currency)
    return STRINGS.common.workers.costUsageLabel(
      anyUnknown || own.some(({ partialCost }) => partialCost),
      own.reduce((sum, { costAmount = 0 }) => sum + costAmount, 0),
      currency,
    )
  })
}

export function boardTotals(workers: Workers, board: SharedBoard): string {
  const members = workersOf(workers, board)
  const tokens = members.reduce((sum, { usage }) => sum + (usage.used ?? 0), 0)
  const withOwnCost = members.filter(({ parentId }) => !board.workers.includes(parentId))
  return joinParts([
    boardCounts(board),
    tokens > 0 && TEXT.context(STRINGS.common.workers.contextUsageLabel(tokens)),
    ...costsOf(withOwnCost.map(({ usage }) => usage)),
  ])
}
