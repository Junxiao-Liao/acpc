import { useEffect, useEffectEvent, useSyncExternalStore } from 'react'

type TakeExcerpt = (excerpt: string) => void

let target: TakeExcerpt | undefined
const watchers = new Set<() => void>()

function setTarget(next: TakeExcerpt | undefined): void {
  target = next
  for (const changed of watchers) changed()
}

const watch = (changed: () => void) => {
  watchers.add(changed)
  return () => {
    watchers.delete(changed)
  }
}

export const useCurrentTarget = (): TakeExcerpt | undefined =>
  useSyncExternalStore(watch, () => target)

export function useReplyTarget(take: TakeExcerpt, open: boolean): void {
  const taken = useEffectEvent(take)
  useEffect(() => {
    if (!open) return
    const own: TakeExcerpt = (excerpt) => taken(excerpt)
    setTarget(own)
    return () => {
      if (target === own) setTarget(undefined)
    }
  }, [open])
}
