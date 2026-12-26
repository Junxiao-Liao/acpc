import { useEffect, useMemo, useState } from 'react'
import { useConversationParts } from '../../features/conversation/useConversationParts'
import { draftKey } from '../../features/conversation/useDraft'
import { pendingPermissions } from '../../features/decisions/approvals/permissions'
import { pendingForms } from '../../features/decisions/questions/questionFields'
import { useHosted } from '../auth/store'
import type { Conversation as Selection } from '../types'
import { canResearch } from './canResearch'
import { hostedQuestions } from './hostedQuestions'
import { useConversation } from './state/useConversation'
import { useHostedControlView } from './useHostedControlView'
import { useHostedSecretExpiry } from './useHostedSecretExpiry'

export function useHostedConversationView(selection: Selection, onClosed: (id: string) => void) {
  const view = useConversation(selection, onClosed)
  const { liveEvents, everyEvent, rows, ready, closed } = view
  const identity = useHosted((state) => state.identity)
  const setIdentity = useHosted((state) => state.setIdentity)
  const conversationKey = draftKey(identity?.email ?? 'hosted', selection.kind, selection.id)
  const parts = useConversationParts({
    conversationKey,
    id: selection.id,
    ready,
    liveEvents,
    everyEvent,
    rows,
  })
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const expiresAt = useHostedSecretExpiry({ selection, identityEmail: identity?.email, onClosed })

  const closePanel = parts.panel.close
  useEffect(() => {
    if (closed) closePanel()
  }, [closed, closePanel])

  const interactive = selection.kind !== 'cloud' && !closed
  const decided = interactive ? liveEvents : null
  const approvals = useMemo(() => (decided === null ? [] : pendingPermissions(decided)), [decided])
  const forms = useMemo(() => (decided === null ? [] : pendingForms(decided)), [decided])
  const questions = useMemo(
    () => hostedQuestions(selection, () => setIdentity(null)),
    [selection, setIdentity],
  )
  const controls = useHostedControlView({
    selection,
    closed,
    liveEvents,
    secretControls: view.secretControls,
    setModelControlSignal,
  })

  return {
    view,
    conversationKey,
    expiresAt,
    modelControlSignal,
    interactive,
    approvals,
    forms,
    questions,
    canResearch: canResearch(selection),
    canSwitch: selection.kind === 'work' && selection.origin === 'local',
    ...parts,
    ...controls,
  }
}

export type HostedConversation = ReturnType<typeof useHostedConversationView>
