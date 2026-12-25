import type { PlanEntry } from './rows'
import { type Fields, firstText, record, textBlock } from './values'

const PLAN_STATUS: Record<string, PlanEntry['status']> = {
  completed: 'done',
  in_progress: 'working',
}

function planEntry(value: unknown): PlanEntry[] {
  const entry = record(value)
  const text = firstText(entry?.content)
  if (entry === null || text === undefined) return []
  return [{ text, status: PLAN_STATUS[String(entry.status)] ?? 'open' }]
}

export function planOf(update: Fields): { entries: PlanEntry[]; text: string } | null {
  const plan = record(update.plan) ?? update
  const entries = Array.isArray(plan.entries) ? plan.entries.flatMap(planEntry) : []
  const text = firstText(plan.content) ?? ''
  return entries.length === 0 && text === '' ? null : { entries, text }
}

export function noticeOf(update: Fields): string | undefined {
  if (update.severity === 'info') return undefined
  const title = firstText(update.title)
  const description = firstText(update.description)
  if (title === undefined) return firstText(update.message)?.trim()
  return [title, description].filter((part) => part !== undefined).join(': ')
}

export function messageText(whole: boolean, content: unknown): string | null {
  if (!whole) return textBlock(content)
  if (content === null) return null
  return Array.isArray(content) ? content.map(textBlock).join('') : textBlock(content)
}
