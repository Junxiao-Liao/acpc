import type { KeyboardEvent } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import { coarsePointer } from './composerCompletionUtils'

type ComposerKeyDownOptions = {
  completionKind: 'slash' | 'file' | undefined
  completionCount: number
  composing: boolean
  setSelected: Dispatch<SetStateAction<number>>
  activateCompletion: (send: boolean) => void
  dismissCompletion: () => void
}

export function useComposerKeyDown({
  completionKind,
  completionCount,
  composing,
  setSelected,
  activateCompletion,
  dismissCompletion,
}: ComposerKeyDownOptions) {
  return (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (completionKind !== undefined && !composing && !event.nativeEvent.isComposing) {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
        dismissCompletion()
        return
      }
      if (completionCount > 0) {
        if (event.key === 'ArrowUp') {
          event.preventDefault()
          setSelected((current) => Math.max(0, current - 1))
          return
        }
        if (event.key === 'ArrowDown') {
          event.preventDefault()
          setSelected((current) => Math.min(completionCount - 1, current + 1))
          return
        }
      }
      if (event.key === 'Tab' && !event.shiftKey) {
        event.preventDefault()
        activateCompletion(false)
        return
      }
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault()
        activateCompletion(true)
        return
      }
    }
    if (event.key !== 'Enter' || event.shiftKey || composing || event.nativeEvent.isComposing || coarsePointer()) return
    event.preventDefault()
    event.currentTarget.form?.requestSubmit()
  }
}
