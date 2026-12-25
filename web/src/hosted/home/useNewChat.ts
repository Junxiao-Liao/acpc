import { useRef, useState } from 'react'

import { draftKey, useDraft } from '../../features/conversation/useDraft'
import type { ModelChoice } from '../../features/models/modelChoices'
import { useHosted } from '../auth/store'
import { submitCloud, switchCloudChat } from '../catalog/api'
import type { AttemptPreview, Conversation } from '../types'
import { type CreatedChat, ensureCreatedChat, handleNewChatSendError } from './newChatCreation'
import { finishNewChatCreation, watchNewChatFirstPreview } from './newChatFirstSend'
import { useNewChatCreationLifetime } from './useNewChatCreationLifetime'

export function useNewChat({
  identity,
  draftName,
  projectId,
  target,
  title,
  onCreated,
}: {
  identity: string
  draftName: string
  projectId: string | null
  target: ModelChoice | null
  title: string | null
  onCreated: (chat: Conversation) => void
}) {
  const draftId = draftKey(identity, 'cloud', draftName)
  const [draft, setDraft] = useDraft(draftId)
  const [sentText, setSentText] = useState<string | null>(null)
  const [notice, setNotice] = useState('')
  const [firstPreview, setFirstPreview] = useState<AttemptPreview | null>(null)
  const createdRef = useRef<CreatedChat | null>(null)
  const createIdRef = useRef<string | null>(null)
  const creatingRef = useRef(false)
  const lifetimeRef = useRef<AbortController | null>(null)
  const previewStreamRef = useRef<EventSource | null>(null)
  const appliedTargetRef = useRef<ModelChoice | null>(null)
  const setIdentity = useHosted((state) => state.setIdentity)

  useNewChatCreationLifetime({
    createdRef,
    createIdRef,
    creatingRef,
    lifetimeRef,
    previewStreamRef,
    setFirstPreview,
  })

  const applyTarget = async (chatId: string, signal: AbortSignal) => {
    if (target === null || appliedTargetRef.current === target) return
    await switchCloudChat(chatId, target.harness, target.id, signal)
    appliedTargetRef.current = target
  }

  const send = async (textOverride?: string): Promise<boolean> => {
    const original = textOverride ?? draft
    const text = original.trim()
    const signal = lifetimeRef.current?.signal
    if (text === '' || sentText !== null || signal === undefined || signal.aborted) return false
    setSentText(text)
    setNotice('')
    try {
      const created = await ensureCreatedChat({
        createdRef,
        createIdRef,
        creatingRef,
        title,
        text,
        projectId,
        signal,
      })
      if (created === null) return false
      await applyTarget(created.id, signal)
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
        onCreated,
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
        onCreated,
        setNotice,
        setIdentity,
      })
    } finally {
      if (!signal.aborted) setSentText(null)
    }
  }

  return { draft, setDraft, sentText, notice, firstPreview, send }
}
