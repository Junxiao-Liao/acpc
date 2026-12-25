import { useEffect, useState } from 'react'
import { useConversationPanel } from '../../features/conversation/panel/useConversationPanel'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import {
  useProjectedWorkers,
  useWorkerTreeRows,
} from '../../features/conversation/useProjectedWorkers'
import { useHosted } from '../auth/store'
import type { Conversation as Selection } from '../types'
import { useConversation } from './state/useConversation'
import { useHostedControlView } from './useHostedControlView'
import { useHostedConversationDecisions } from './useHostedConversationDecisions'
import { useHostedConversationScroll } from './useHostedConversationScroll'
import { useHostedSecretExpiry } from './useHostedSecretExpiry'

export function useHostedConversationView(selection: Selection, onClosed: (id: string) => void) {
  const view = useConversation(selection, onClosed)
  const identity = useHosted((state) => state.identity)
  const draftId = draftKey(identity?.email ?? 'hosted', selection.kind, selection.id)
  const [draft, setDraft] = useDraft(draftId)
  const panel = useConversationPanel(draftId)
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const scroll = useHostedConversationScroll(draftId, view.ready, view.rows, view.preview)
  const expiresAt = useHostedSecretExpiry({ selection, identityEmail: identity?.email, onClosed })

  const closePanel = panel.close
  useEffect(() => {
    if (view.closed) closePanel()
  }, [view.closed, closePanel])

  const interactive = (selection.kind === 'secret' || selection.kind === 'work') && !view.closed
  const decisions = useHostedConversationDecisions(interactive, view.liveEvents)
  const workers = useProjectedWorkers(view.workerEvents)
  const workerRows = useWorkerTreeRows(workers, selection.id)
  const canSwitch = selection.kind === 'work' && selection.origin === 'local'
  const controls = useHostedControlView({
    selection,
    closed: view.closed,
    liveEvents: view.liveEvents,
    secretControls: view.secretControls,
    setModelControlSignal,
  })

  return {
    view,
    draftId,
    draft,
    setDraft,
    panel,
    expiresAt,
    modelControlSignal,
    ...scroll,
    interactive,
    ...decisions,
    workers,
    workerRows,
    canSwitch,
    ...controls,
  }
}
