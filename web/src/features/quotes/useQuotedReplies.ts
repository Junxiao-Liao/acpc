import { useMemo } from 'react'

import {
  type MessageParts,
  readReplies,
  withNote,
  withoutReply,
  withReply,
  writeReplies,
} from './quotedReplies'
import { useReplyTarget } from './replyTarget'

export function useQuotedReplies(
  message: string,
  setMessage: (value: string) => void,
  { fieldId, open }: { fieldId: string; open: boolean },
) {
  const parts = useMemo(() => readReplies(message), [message])
  const setParts = (next: MessageParts) => setMessage(writeReplies(next))
  const setPartsAndGoOn = (next: MessageParts) => {
    setParts(next)
    document.getElementById(fieldId)?.focus()
  }

  useReplyTarget((excerpt) => setPartsAndGoOn(withReply(parts, excerpt)), open)

  return {
    ...parts,
    setText: (text: string) => setParts({ ...parts, text }),
    setNote: (index: number, note: string) => setParts(withNote(parts, index, note)),
    remove: (index: number) => setPartsAndGoOn(withoutReply(parts, index)),
  }
}

export type QuotedReplies = ReturnType<typeof useQuotedReplies>
