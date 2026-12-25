import { useMemo, useSyncExternalStore } from 'react'

import { parseRoute, type Route, routeAddress } from './routes'

const listeners = new Set<() => void>()
const reopened = new Set<() => void>()

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  window.addEventListener('hashchange', listener)
  window.addEventListener('popstate', listener)
  return () => {
    listeners.delete(listener)
    window.removeEventListener('hashchange', listener)
    window.removeEventListener('popstate', listener)
  }
}

export function watchOpenedAgain(listener: () => void): () => void {
  reopened.add(listener)
  return () => {
    reopened.delete(listener)
  }
}

export function openAgain(): void {
  for (const listener of reopened) listener()
}

export function goTo(route: Route, { replace = false }: { replace?: boolean } = {}): void {
  const address = routeAddress(route)
  if (window.location.hash === address) {
    openAgain()
    return
  }
  if (replace) window.history.replaceState(null, '', address)
  else window.history.pushState(null, '', address)
  for (const listener of listeners) listener()
}

export function useRoute(): Route {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash)
  return useMemo(() => parseRoute(hash), [hash])
}
