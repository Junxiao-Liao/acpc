import { lazy, Suspense, useEffect } from 'react'

import { STRINGS } from '../../strings'
import type { SearchGroup } from './searchItems'

const SearchDialog = lazy(() => import('./SearchDialog'))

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
  return (
    <Suspense fallback={null}>
      <SearchDialog
        label={label}
        groups={groups()}
        loadMore={loadMore}
        onClose={() => onOpenChange(false)}
      />
    </Suspense>
  )
}
