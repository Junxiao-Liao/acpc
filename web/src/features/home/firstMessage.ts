import { useEffect } from 'react'
import { create } from 'zustand'

import { STRINGS } from '../../strings'

type FirstMessage = { sentText: string | null; notice: string }

const TITLE_CHARACTERS = 80

const NOTHING: FirstMessage = { sentText: null, notice: '' }

const useFirstMessages = create<Record<string, FirstMessage>>(() => ({}))
const shownStartPages = new Set<string>()

export function titleOfMessage(message: string): string {
  const [firstLine] = message.trim().split('\n', 1)
  return [...firstLine.trim()].slice(0, TITLE_CHARACTERS).join('')
}

export const problemOfMessage = (message: string, problem: string): string =>
  STRINGS.home.problemOfMessage(titleOfMessage(message), problem)

export const startPageIsShown = (draft: string): boolean => shownStartPages.has(draft)

export const setFirstMessage = (draft: string, change: Partial<FirstMessage>): void =>
  useFirstMessages.setState((all) => ({ [draft]: { ...(all[draft] ?? NOTHING), ...change } }))

export function useFirstMessage(draft: string): FirstMessage {
  useEffect(() => {
    shownStartPages.add(draft)
    return () => {
      shownStartPages.delete(draft)
      setFirstMessage(draft, { notice: '' })
    }
  }, [draft])
  return useFirstMessages((all) => all[draft]) ?? NOTHING
}
