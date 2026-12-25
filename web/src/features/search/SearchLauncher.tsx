import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react'

import { STRINGS } from '../../strings'
import { usePreload } from '../navigation/usePreload'
import { LoadingSearch } from './LoadingSearch'
import type { SearchGroup } from './searchItems'

const loadSearch = () => import('./SearchDialog')

const SearchDialog = lazy(loadSearch)

const IS_APPLE = /Mac|iPhone|iPad/.test(navigator.platform)

export const SEARCH_SHORTCUT = STRINGS.frame.searchShortcut(IS_APPLE)

export function SearchLauncher({
  open,
  onOpenChange,
  label,
  groups,
  loadMore,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  label: string
  groups: () => readonly SearchGroup[]
  loadMore?: () => Promise<void>
}) {
  const [typed, setTyped] = useState('')
  const focusedBefore = useRef<Element | null>(null)
  usePreload(loadSearch)
  useEffect(() => {
    if (open) return
    setTyped('')
    focusedBefore.current = null
  }, [open])
  const rememberFocus = useCallback((element: Element | null) => {
    focusedBefore.current = element
  }, [])
  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      const command = IS_APPLE ? event.metaKey : event.ctrlKey
      if (!command || event.shiftKey || event.altKey || event.key.toLowerCase() !== 'k') return
      event.preventDefault()
      onOpenChange(true)
    }
    window.addEventListener('keydown', keydown)
    return () => window.removeEventListener('keydown', keydown)
  }, [onOpenChange])
  if (!open) return null
  const close = () => onOpenChange(false)
  return (
    <Suspense
      fallback={
        <LoadingSearch
          label={label}
          onTyped={setTyped}
          onFocusTaken={rememberFocus}
          onClose={close}
        />
      }
    >
      <SearchDialog
        label={label}
        groups={groups()}
        typed={typed}
        loadMore={loadMore}
        returnFocus={() => {
          const { current } = focusedBefore
          return current instanceof HTMLElement && current !== document.body ? current : true
        }}
        onClose={close}
      />
    </Suspense>
  )
}
