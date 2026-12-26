import { useRef } from 'react'

import { draftKey, getDraft, moveDraft, useDraft } from '../../features/conversation/useDraft'
import {
  problemOfMessage,
  setFirstMessage,
  startPageIsShown,
  useFirstMessage,
} from '../../features/home/firstMessage'
import type { ModelChoice } from '../../features/models/modelChoices'
import { useToast } from '../../interface/overlays/Toast'
import { useHosted } from '../auth/store'
import { whileSignedIn } from '../auth/whileSignedIn'
import { failureStatus, switchCloudChat } from '../catalog/api'
import {
  keepFirstMessage,
  sendCloudMessage,
  sendFailure,
} from '../conversation/state/cloudMessages'
import type { Conversation } from '../types'
import { type CreatedChat, ensureCreatedChat, moveLaterDraft } from './newChatCreation'

export function useNewChat({
  identity,
  draftName,
  projectId,
  target,
  onCreated,
}: {
  identity: string
  draftName: string
  projectId: string | null
  target: ModelChoice | null
  onCreated: (chat: Conversation, shown: boolean) => void
}) {
  const draftId = draftKey(identity, 'cloud', draftName)
  const [draft, setDraft] = useDraft(draftId)
  const { sentText, notice } = useFirstMessage(draftId)
  const createdRef = useRef<CreatedChat | null>(null)
  const createIdRef = useRef<string | null>(null)
  const creatingRef = useRef(false)
  const appliedTargetRef = useRef<ModelChoice | null>(null)
  const setIdentity = useHosted((state) => state.setIdentity)
  const toast = useToast()

  const tellProblem = (original: string, problem: string) => {
    if (startPageIsShown(draftId)) return setFirstMessage(draftId, { notice: problem })
    toast(problemOfMessage(original, problem), 'error')
    const chatId = createdRef.current?.id
    if (chatId !== undefined && getDraft(draftId) === original)
      moveDraft(draftId, draftKey(identity, 'cloud', chatId))
  }

  const applyTarget = async (chatId: string, signal: AbortSignal) => {
    if (target === null || appliedTargetRef.current === target) return
    await switchCloudChat(chatId, target.harness, target.id, signal)
    appliedTargetRef.current = target
  }

  const startChat = async (original: string, text: string, signal: AbortSignal) => {
    const created = await ensureCreatedChat({
      createdRef,
      createIdRef,
      creatingRef,
      text,
      projectId,
      signal,
    })
    if (created === null) return false
    await applyTarget(created.id, signal)
    const message = { text, afterSeq: 0, requestId: created.requestId }
    const attempt = await sendCloudMessage(created.id, message, signal)
    if (signal.aborted) return false
    keepFirstMessage(created.id, { attempt, text })
    moveLaterDraft(identity, draftId, created.id, original)
    setDraft('')
    const chat: Conversation = { kind: 'cloud', id: created.id, title: created.title }
    onCreated(chat, startPageIsShown(draftId))
    return true
  }

  const send = async (textOverride?: string): Promise<boolean> => {
    const original = textOverride ?? draft
    const text = original.trim()
    if (text === '' || sentText !== null) return false
    const { signal, release } = whileSignedIn()
    setFirstMessage(draftId, { sentText: text, notice: '' })
    try {
      return await startChat(original, text, signal)
    } catch (error) {
      if (signal.aborted) return false
      if (failureStatus(error) === 401) setIdentity(null)
      else tellProblem(original, sendFailure(error))
      return false
    } finally {
      release()
      setFirstMessage(draftId, { sentText: null })
    }
  }

  return { draft, setDraft, sentText, notice, send }
}
