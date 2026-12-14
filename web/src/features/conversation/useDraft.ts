import { useEffect, useState } from 'react'

const drafts = new Map<string, string>()

export function draftKey(identity: string, kind: string, id: string): string {
  return `${identity}\n${kind}\n${id}`
}

export function useDraft(key: string): [string, (value: string) => void] {
  const [draft, setDraftState] = useState(() => drafts.get(key) ?? '')
  useEffect(() => {
    setDraftState(drafts.get(key) ?? '')
  }, [key])
  const setDraft = (value: string) => {
    if (value === '') drafts.delete(key)
    else drafts.set(key, value)
    setDraftState(value)
  }
  return [draft, setDraft]
}

export function getDraft(key: string): string {
  return drafts.get(key) ?? ''
}

export function clearDraftIfUnchanged(key: string, value: string): void {
  if (drafts.get(key) === value) drafts.delete(key)
}

export function writeDraft(key: string, value: string): void {
  if (value === '') drafts.delete(key)
  else drafts.set(key, value)
}

export function moveDraft(from: string, to: string): void {
  const value = drafts.get(from)
  if (value !== undefined) drafts.set(to, value)
}

export function purgeDrafts(prefix?: string): void {
  if (prefix === undefined) {
    drafts.clear()
    return
  }
  for (const key of [...drafts.keys()]) {
    if (key.startsWith(prefix)) drafts.delete(key)
  }
}
