import type { Dispatch, KeyboardEvent, SetStateAction } from 'react'

import { coarsePointer } from './composerCompletionUtils'

type ComposerKeyDownOptions = {
  completionKind: 'slash' | 'file' | undefined
  completionCount: number
  composing: boolean
  setSelected: Dispatch<SetStateAction<number>>
  activateCompletion: (send: boolean) => void
  dismissCompletion: () => void
}

function handleCompletionKeyDown(
  event: KeyboardEvent<HTMLTextAreaElement>,
  completionCount: number,
  setSelected: Dispatch<SetStateAction<number>>,
  activateCompletion: (send: boolean) => void,
  dismissCompletion: () => void,
): boolean {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    dismissCompletion()
    return true
  }
  if (completionCount > 0 && event.key === 'ArrowUp') {
    event.preventDefault()
    setSelected((current) => Math.max(0, current - 1))
    return true
  }
  if (completionCount > 0 && event.key === 'ArrowDown') {
    event.preventDefault()
    setSelected((current) => Math.min(completionCount - 1, current + 1))
    return true
  }
  if ((event.key === 'Tab' || event.key === 'Enter') && !event.shiftKey) {
    event.preventDefault()
    activateCompletion(event.key === 'Enter')
    return true
  }
  return false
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
    const activeComposition = composing || event.nativeEvent.isComposing
    if (
      completionKind !== undefined &&
      !activeComposition &&
      handleCompletionKeyDown(
        event,
        completionCount,
        setSelected,
        activateCompletion,
        dismissCompletion,
      )
    ) {
      return
    }
    if (event.key !== 'Enter' || event.shiftKey || activeComposition || coarsePointer()) return
    event.preventDefault()
    event.currentTarget.form?.requestSubmit()
  }
}
