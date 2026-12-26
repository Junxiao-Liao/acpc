import { useEffect, useState } from 'react'

const STORED = 'acpc-draft\n'
const TEMPORARY = 'secret'

type DraftPart = { text: string; leaving: boolean }

const unstored = new Map<string, string>()
const partsWhileSending = new Map<string, readonly DraftPart[]>()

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

function showDrafts(): void {
  for (const show of shownDrafts) show()
}

const removeStored = (key: string): void =>
  fromStorage((storage) => storage.removeItem(STORED + key), undefined)

const storedKeys = (): string[] =>
  fromStorage((storage) => Object.keys(storage), [])
    .filter((name) => name.startsWith(STORED))
    .map((name) => name.slice(STORED.length))

const keptText = (key: string): string =>
  unstored.get(key) ?? fromStorage((storage) => storage.getItem(STORED + key), null) ?? ''

function keepText(key: string, value: string): void {
  unstored.delete(key)
  if (value !== '' && !isTemporary(key) && store(key, value)) return
  removeStored(key)
  if (value !== '') unstored.set(key, value)
}

const isLeaving = ({ leaving }: DraftPart): boolean => leaving

const staying = (text: string): DraftPart => ({ text, leaving: false })

const textOf = (parts: readonly DraftPart[]): string =>
  parts
    .map(({ text }) => text)
    .filter((text) => text !== '')
    .join('\n\n')

const partsOf = (key: string): readonly DraftPart[] =>
  partsWhileSending.get(key) ?? [staying(keptText(key))]

function keepParts(key: string, parts: readonly DraftPart[]): void {
  if (parts.some(isLeaving)) partsWhileSending.set(key, parts)
  else partsWhileSending.delete(key)
  keepText(key, textOf(parts))
}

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
  return textOf(partsOf(key).filter((part) => !isLeaving(part)))
}

function writeDraft(key: string, value: string): void {
  keepParts(key, [...partsOf(key).filter(isLeaving), staying(value)])
}

export function takeDraft(key: string, sent: string): (accepted: boolean) => void {
  const taken: DraftPart = { text: sent, leaving: true }
  keepParts(key, [...partsOf(key).filter(isLeaving), taken])
  showDrafts()
  return (accepted) => {
    const parts = partsOf(key)
    if (!parts.includes(taken)) return
    const settled = accepted ? [] : [staying(sent)]
    keepParts(
      key,
      parts.flatMap((part) => (part === taken ? settled : [part])),
    )
    showDrafts()
  }
}

export function returnToDraft(key: string, unsent: readonly string[]): void {
  if (unsent.length === 0) return
  keepParts(key, [...unsent.map(staying), ...partsOf(key)])
  showDrafts()
}

export function moveDraft(from: string, to: string): void {
  const value = getDraft(from)
  if (value === '') return
  writeDraft(from, '')
  writeDraft(to, textOf([staying(getDraft(to)), staying(value)]))
  showDrafts()
}

const deleteDrafts = (matches: (key: string) => boolean): void => {
  for (const key of [...unstored.keys(), ...storedKeys()].filter(matches)) {
    partsWhileSending.delete(key)
    keepText(key, '')
  }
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
