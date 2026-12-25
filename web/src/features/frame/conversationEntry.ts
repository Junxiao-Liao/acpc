import type { DotState } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { Route } from '../navigation/routes'

export type ConversationEntry = {
  id: string
  kind: 'chat' | 'temporary' | 'session'
  title: string
  detail?: string
  folder?: string
  changedAt: number
  route: Extract<Route, { id: string }>
  state?: Extract<DotState, 'working' | 'waiting' | 'unread'>
  online?: boolean
}

export type EntryGroup = { label: string; entries: ConversationEntry[] }

const DAY_MS = 86_400_000

function startOfDay(time: number): number {
  const day = new Date(time)
  day.setHours(0, 0, 0, 0)
  return day.getTime()
}

function groupLabel(changedAt: number, now: number): string {
  const today = startOfDay(now)
  if (changedAt >= today) return STRINGS.frame.groups.today
  if (changedAt >= startOfDay(today - DAY_MS / 2)) return STRINGS.frame.groups.yesterday
  if (changedAt >= startOfDay(today - 6.5 * DAY_MS)) return STRINGS.frame.groups.lastSevenDays
  const sameYear = new Date(changedAt).getFullYear() === new Date(now).getFullYear()
  return new Date(changedAt).toLocaleDateString(STRINGS.common.locale, {
    month: 'long',
    ...(sameYear ? {} : { year: 'numeric' }),
  })
}

const byLatestChange = (entries: readonly ConversationEntry[]): ConversationEntry[] =>
  [...entries].sort((a, b) => b.changedAt - a.changedAt || b.id.localeCompare(a.id))

export function groupByTime(entries: readonly ConversationEntry[], now: number): EntryGroup[] {
  const groups: EntryGroup[] = []
  for (const entry of byLatestChange(entries)) {
    const label = groupLabel(entry.changedAt, now)
    const last = groups.at(-1)
    if (last?.label === label) last.entries.push(entry)
    else groups.push({ label, entries: [entry] })
  }
  return groups
}

export function shownTime(time: number, now: number): string {
  if (time >= startOfDay(now))
    return new Date(time).toLocaleTimeString(STRINGS.common.locale, {
      hour: '2-digit',
      minute: '2-digit',
    })
  if (time >= startOfDay(startOfDay(now) - DAY_MS / 2)) return STRINGS.frame.groups.yesterday
  return new Date(time).toLocaleDateString(STRINGS.common.locale, {
    day: 'numeric',
    month: 'short',
  })
}
