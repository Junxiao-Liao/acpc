import { useCallback, useState } from 'react'

import type { Artifact } from '../../../hosted/artifacts/artifacts'

export type PanelContent =
  | { kind: 'details' }
  | { kind: 'artifact'; artifact: Artifact }
  | { kind: 'worker'; id: string }
  | { kind: 'research'; turnId: string }
  | { kind: 'changes' }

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
  const openResearch = useCallback((turnId: string) => show({ kind: 'research', turnId }), [show])
  const openDetails = useCallback(() => show({ kind: 'details' }), [show])
  const toggle = useCallback(
    (kind: 'details' | 'changes') =>
      setShown((current) =>
        current?.key === conversationKey && current.content.kind === kind
          ? null
          : { key: conversationKey, content: { kind } },
      ),
    [conversationKey],
  )
  const toggleDetails = useCallback(() => toggle('details'), [toggle])
  const toggleChanges = useCallback(() => toggle('changes'), [toggle])
  return {
    content,
    close,
    openArtifact,
    openWorker,
    openResearch,
    openDetails,
    toggleDetails,
    toggleChanges,
  }
}

export type ConversationPanelState = ReturnType<typeof useConversationPanel>
