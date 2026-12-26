import { useEffect, useRef } from 'react'

export type LoadMore = () => Promise<boolean>

const TIME_BEFORE_NEXT_TRY_MS = 2000

const pause = (milliseconds: number) =>
  new Promise((resolve) => {
    setTimeout(resolve, milliseconds)
  })

export function useAllPages(load: LoadMore | undefined, query: string): boolean {
  const loadRef = useRef(load)
  loadRef.current = load
  const loading = load !== undefined && query.trim() !== ''
  useEffect(() => {
    if (!loading) return
    let wanted = true
    const loadAll = async () => {
      while (wanted) {
        const loaded = await loadRef.current?.()
        await pause(loaded === false ? TIME_BEFORE_NEXT_TRY_MS : 0)
      }
    }
    void loadAll()
    return () => {
      wanted = false
    }
  }, [loading])
  return loading
}
