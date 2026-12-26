import { useEffect, useRef, useState } from 'react'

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
import { submitCloud, switchCloudChat } from '../catalog/api'
import type { AttemptPreview, Conversation } from '../types'
import { type CreatedChat, ensureCreatedChat, handleNewChatSendError } from './newChatCreation'
import { finishNewChatCreation, watchNewChatFirstPreview } from './newChatFirstSend'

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
  const [firstPreview, setFirstPreview] = useState<AttemptPreview | null>(null)
  const createdRef = useRef<CreatedChat | null>(null)
  const createIdRef = useRef<string | null>(null)
  const creatingRef = useRef(false)
  const previewStreamRef = useRef<EventSource | null>(null)
  const appliedTargetRef = useRef<ModelChoice | null>(null)
  const setIdentity = useHosted((state) => state.setIdentity)
  const toast = useToast()

  useEffect(() => () => previewStreamRef.current?.close(), [])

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

  const send = async (textOverride?: string): Promise<boolean> => {
    const original = textOverride ?? draft
    const text = original.trim()
    if (text === '' || sentText !== null) return false
    const { signal, release } = whileSignedIn()
    const openCreated = (chat: Conversation) => onCreated(chat, startPageIsShown(draftId))
    setFirstMessage(draftId, { sentText: text, notice: '' })
    try {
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
      if (startPageIsShown(draftId))
        watchNewChatFirstPreview(
          previewStreamRef,
          setFirstPreview,
          created.id,
          created.requestId,
          signal,
        )
      await submitCloud(created.id, text, 0, created.requestId, signal)
      if (signal.aborted) return false
      finishNewChatCreation(
        identity,
        draftId,
        created.id,
        original,
        created.title,
        setDraft,
        openCreated,
      )
      return true
    } catch (error) {
      return await handleNewChatSendError({
        error,
        createdRef,
        identity,
        draftId,
        original,
        signal,
        setDraft,
        onCreated: openCreated,
        setNotice: (problem) => tellProblem(original, problem),
        setIdentity,
      })
    } finally {
      release()
      previewStreamRef.current?.close()
      setFirstMessage(draftId, { sentText: null })
    }
  }

  return { draft, setDraft, sentText, notice, firstPreview, send }
}
