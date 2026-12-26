import { useEffect, useState } from 'react'

const STORED = 'acpc-draft\n'
const TEMPORARY = 'secret'

const unstored = new Map<string, string>()

const isTemporary = (key: string): boolean => key.split('\n')[1] === TEMPORARY

function fromStorage<T>(read: (storage: Storage) => T, otherwise: T): T {
  try {
    return read(window.localStorage)
  } catch {
    return otherwise
  }
}

const store = (key: string, value: string): boolean =>
  fromStorage((storage) => {
    storage.setItem(STORED + key, value)
    return true
  }, false)

const shownDrafts = new Set<() => void>()

const removeStored = (key: string): void =>
  fromStorage((storage) => storage.removeItem(STORED + key), undefined)

const storedKeys = (): string[] =>
  fromStorage((storage) => Object.keys(storage), [])
    .filter((name) => name.startsWith(STORED))
    .map((name) => name.slice(STORED.length))

export function draftKey(identity: string, kind: string, id: string): string {
  return `${identity}\n${kind}\n${id}`
}

export function useDraft(key: string): [string, (value: string) => void] {
  const [draft, setDraftState] = useState(() => getDraft(key))
  useEffect(() => {
    const show = () => setDraftState(getDraft(key))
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
  return unstored.get(key) ?? fromStorage((storage) => storage.getItem(STORED + key), null) ?? ''
}

export function clearDraftIfUnchanged(key: string, value: string): void {
  if (getDraft(key) === value) writeDraft(key, '')
}

export function writeDraft(key: string, value: string): void {
  unstored.delete(key)
  if (value !== '' && !isTemporary(key) && store(key, value)) return
  removeStored(key)
  if (value !== '') unstored.set(key, value)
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
  const value = getDraft(from)
  if (value === '') return
  writeDraft(to, value)
  writeDraft(from, '')
}

const deleteDrafts = (matches: (key: string) => boolean): void => {
  for (const key of [...unstored.keys(), ...storedKeys()]) if (matches(key)) writeDraft(key, '')
}

export function purgeDrafts(prefix: string): void {
  deleteDrafts((key) => key.startsWith(prefix))
}

export function purgeDraftsOf(ids: readonly string[]): void {
  deleteDrafts((key) => ids.some((id) => key.endsWith(`\n${id}`)))
}

export function keepOnlyDraftsOf(identity: string): void {
  deleteDrafts((key) => !key.startsWith(`${identity}\n`))
}
