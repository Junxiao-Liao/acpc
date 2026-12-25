import { useEffect } from 'react'

import { COMPOSER_AREA_ID } from './composer/Composer'

const focused = new Set<string>()

export function useRememberedFocus(conversationKey: string, ready: boolean) {
  useEffect(() => {
    if (ready && focused.has(conversationKey)) document.getElementById(COMPOSER_AREA_ID)?.focus()
  }, [conversationKey, ready])

  useEffect(
    () => () => {
      if (document.activeElement?.id === COMPOSER_AREA_ID) focused.add(conversationKey)
      else focused.delete(conversationKey)
    },
    [conversationKey],
  )
}
