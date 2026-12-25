import { useCallback, useState } from 'react'

import type { Artifact } from '../../../hosted/artifacts/artifacts'

export type PanelContent =
  { kind: 'details' } | { kind: 'artifact'; artifact: Artifact } | { kind: 'worker'; id: string }

export function useConversationPanel(conversationKey: string) {
  const [shown, setShown] = useState<{ key: string; content: PanelContent } | null>(null)
  const content = shown?.key === conversationKey ? shown.content : null
  const show = useCallback(
    (next: PanelContent) => setShown({ key: conversationKey, content: next }),
    [conversationKey],
  )
  const close = useCallback(() => setShown(null), [])
  const openArtifact = useCallback(
    (artifact: Artifact) => show({ kind: 'artifact', artifact }),
    [show],
  )
  const openWorker = useCallback((id: string) => show({ kind: 'worker', id }), [show])
  const openDetails = useCallback(() => show({ kind: 'details' }), [show])
  const toggleDetails = useCallback(
    () =>
      setShown((current) =>
        current?.key === conversationKey && current.content.kind === 'details'
          ? null
          : { key: conversationKey, content: { kind: 'details' } },
      ),
    [conversationKey],
  )
  return { content, close, openArtifact, openWorker, openDetails, toggleDetails }
}

export type ConversationPanelState = ReturnType<typeof useConversationPanel>
