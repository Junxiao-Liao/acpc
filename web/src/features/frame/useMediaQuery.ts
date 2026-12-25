import { useCallback, useSyncExternalStore } from 'react'

export const PHONE = '(max-width: 767px)'
export const NO_ROOM_FOR_PANEL = '(max-width: 939px)'
export const NO_ROOM_FOR_SIDEBAR_AND_PANEL = '(max-width: 1239px)'

export function useMediaQuery(query: string): boolean {
  const subscribe = useCallback(
    (listener: () => void) => {
      const media = window.matchMedia(query)
      media.addEventListener('change', listener)
      return () => media.removeEventListener('change', listener)
    },
    [query],
  )
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches)
}
