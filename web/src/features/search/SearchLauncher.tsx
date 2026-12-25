import { useEffect } from 'react'

import { STRINGS } from '../../strings'
import { SearchDialog, type SearchProps } from './SearchDialog'

const IS_APPLE = /Mac|iPhone|iPad/.test(navigator.platform)

export const SEARCH_SHORTCUT = STRINGS.frame.searchShortcut(IS_APPLE)

export function SearchLauncher({
  open,
  onOpenChange,
  ...search
}: Omit<SearchProps, 'onClose'> & {
  open: boolean
  onOpenChange: (open: boolean) => void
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
  return open ? <SearchDialog {...search} onClose={() => onOpenChange(false)} /> : null
}
