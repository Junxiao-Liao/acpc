import { useEffect, useState } from 'react'

const STORAGE_KEY = 'acpc-drafts'
const TEMPORARY = 'secret'

const isDraft = (entry: unknown): entry is [string, string] =>
  Array.isArray(entry) && entry.length === 2 && entry.every((part) => typeof part === 'string')

function draftsOfThisTab(): [string, string][] {
  try {
    const stored: unknown = JSON.parse(window.sessionStorage.getItem(STORAGE_KEY) ?? '[]')
    return Array.isArray(stored) ? stored.filter(isDraft) : []
  } catch {
    return []
  }
}

const drafts = new Map<string, string>(draftsOfThisTab())
const shownDrafts = new Set<() => void>()

function storeDrafts(): void {
  const lasting = [...drafts].filter(([key]) => key.split('\n')[1] !== TEMPORARY)
  try {
    if (lasting.length === 0) window.sessionStorage.removeItem(STORAGE_KEY)
    else window.sessionStorage.setItem(STORAGE_KEY, JSON.stringify(lasting))
  } catch {}
}

export function draftKey(identity: string, kind: string, id: string): string {
  return `${identity}\n${kind}\n${id}`
}

export function useDraft(key: string): [string, (value: string) => void] {
  const [draft, setDraftState] = useState(() => drafts.get(key) ?? '')
  useEffect(() => {
    const show = () => setDraftState(drafts.get(key) ?? '')
    show()
    shownDrafts.add(show)
    return () => {
      shownDrafts.delete(show)
    }
  }, [key])
  const setDraft = (value: string) => {
    writeDraft(key, value)
    setDraftState(value)
  }
  return [draft, setDraft]
}

export function getDraft(key: string): string {
  return drafts.get(key) ?? ''
}

export function clearDraftIfUnchanged(key: string, value: string): void {
  if (drafts.get(key) === value) writeDraft(key, '')
}

export function writeDraft(key: string, value: string): void {
  if (value === '') drafts.delete(key)
  else drafts.set(key, value)
  storeDrafts()
}

export function returnToDraft(key: string, unsent: readonly string[]): void {
  if (unsent.length === 0) return
  writeDraft(key, [...unsent, getDraft(key)].filter((part) => part !== '').join('\n\n'))
  for (const show of shownDrafts) show()
}

export function draftWithoutSent(key: string, sent: string): string {
  const draft = getDraft(key)
  if (draft === sent) return ''
  return draft.endsWith(`\n\n${sent}`) ? draft.slice(0, -sent.length - 2) : draft
}

export function moveDraft(from: string, to: string): void {
  const value = drafts.get(from)
  if (value !== undefined) writeDraft(to, value)
}

const deleteDrafts = (matches: (key: string) => boolean): void => {
  for (const key of [...drafts.keys()]) if (matches(key)) drafts.delete(key)
  storeDrafts()
}

export function purgeDrafts(prefix: string): void {
  deleteDrafts((key) => key.startsWith(prefix))
}

export function keepOnlyDraftsOf(identity: string): void {
  deleteDrafts((key) => !key.startsWith(`${identity}\n`))
}
