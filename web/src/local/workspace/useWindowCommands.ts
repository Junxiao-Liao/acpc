import { useCallback, useEffect } from 'react'

import { goTo } from '../../features/navigation/useRoute'
import type { LocalApi, WindowCommand } from '../api'

export function useWindowCommands(api: LocalApi | undefined, onSearch: () => void) {
  const watch = useCallback(
    (wanted: WindowCommand, onCommand: () => void) =>
      api?.watchCommands?.((command) => {
        if (command === wanted) onCommand()
      }) ?? (() => {}),
    [api],
  )
  useEffect(() => watch('new-session', () => goTo({ page: 'new' })), [watch])
  useEffect(() => watch('settings', () => goTo({ page: 'settings', section: null })), [watch])
  useEffect(() => watch('search', onSearch), [watch, onSearch])
  return useCallback((onCommand: () => void) => watch('sidebar', onCommand), [watch])
}
