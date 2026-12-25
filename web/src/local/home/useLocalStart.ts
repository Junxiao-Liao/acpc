import { useEffect, useRef, useState } from 'react'

import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import {
  clearDraftIfUnchanged,
  draftKey,
  getDraft,
  moveDraft,
  useDraft,
  writeDraft,
} from '../../features/conversation/useDraft'
import type { ModelChoice } from '../../features/models/modelChoices'
import { STRINGS } from '../../strings'
import { errorMessage, type LocalApi, replyError, requireData, requireSuccess } from '../api'

const START_DRAFT = draftKey('local', 'session', 'new')

function moveStartDraft(sessionId: string, sent: string, accepted: boolean): void {
  const sessionDraft = draftKey('local', 'session', sessionId)
  const current = getDraft(START_DRAFT)
  if (accepted && current === sent) {
    clearDraftIfUnchanged(START_DRAFT, sent)
    return
  }
  if (current === '') {
    if (!accepted) writeDraft(sessionDraft, sent)
    return
  }
  moveDraft(START_DRAFT, sessionDraft)
}

async function firstMessageProblem(
  api: LocalApi,
  sessionId: string,
  target: ModelChoice,
  text: string,
  research: ResearchRequest | undefined,
): Promise<string | null> {
  try {
    if (target.id !== '') {
      const changed = await api.setModel(sessionId, target.id)
      if (changed.status !== 200) return replyError(changed, STRINGS.errors.local.changeModel)
    }
    const reply = await api.prompt(sessionId, text, research)
    return reply.status === 202
      ? null
      : replyError(reply, STRINGS.works.localStart.firstMessageRejected)
  } catch {
    return STRINGS.works.localStart.firstMessageUncertain
  }
}

export function useLocalStart({
  api,
  target,
  onStarted,
  report,
}: {
  api: LocalApi | undefined
  target: ModelChoice | null
  onStarted: (id: string) => void
  report: (message: string) => void
}) {
  const [draft, setDraft] = useDraft(START_DRAFT)
  const [sending, setSending] = useState(false)
  const [notice, setNotice] = useState('')
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const send = async (textOverride?: string, research?: ResearchRequest): Promise<boolean> => {
    const text = textOverride ?? draft
    if (api === undefined || target === null || sending || text.trim() === '') return false
    setSending(true)
    setNotice('')
    let sessionId: string
    try {
      sessionId = requireData(requireSuccess(await api.create(target.harness))).id
    } catch (error) {
      if (mountedRef.current) {
        setNotice(errorMessage(error, STRINGS.errors.local.startSessionDraftPreserved))
        setSending(false)
      }
      return false
    }
    if (!mountedRef.current) return false
    const problem = await firstMessageProblem(api, sessionId, target, text, research)
    moveStartDraft(sessionId, text, problem === null)
    if (!mountedRef.current) return false
    if (problem !== null) report(problem)
    onStarted(sessionId)
    return problem === null
  }

  return { draft, setDraft, sending, notice, send }
}
