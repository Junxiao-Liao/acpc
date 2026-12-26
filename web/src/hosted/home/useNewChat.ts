import { useRef, useState } from 'react'

import { draftKey, useDraft } from '../../features/conversation/useDraft'
import type { ModelChoice } from '../../features/models/modelChoices'
import { useHosted } from '../auth/store'
import { failureStatus, switchCloudChat } from '../catalog/api'
import {
  cloudSendFailure,
  keepFirstMessage,
  sendCloudMessage,
} from '../conversation/state/cloudMessages'
import type { Conversation } from '../types'
import { type CreatedChat, ensureCreatedChat, moveLaterDraft } from './newChatCreation'
import { useNewChatCreationLifetime } from './useNewChatCreationLifetime'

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
  onCreated: (chat: Conversation) => void
}) {
  const draftId = draftKey(identity, 'cloud', draftName)
  const [draft, setDraft] = useDraft(draftId)
  const [sentText, setSentText] = useState<string | null>(null)
  const [notice, setNotice] = useState('')
  const createdRef = useRef<CreatedChat | null>(null)
  const createIdRef = useRef<string | null>(null)
  const creatingRef = useRef(false)
  const lifetimeRef = useRef<AbortController | null>(null)
  const appliedTargetRef = useRef<ModelChoice | null>(null)
  const setIdentity = useHosted((state) => state.setIdentity)

  useNewChatCreationLifetime({ createdRef, createIdRef, creatingRef, lifetimeRef })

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
    onCreated({ kind: 'cloud', id: created.id, title: created.title })
    return true
  }

  const send = async (textOverride?: string): Promise<boolean> => {
    const original = textOverride ?? draft
    const text = original.trim()
    const signal = lifetimeRef.current?.signal
    if (text === '' || sentText !== null || signal === undefined || signal.aborted) return false
    setSentText(text)
    setNotice('')
    try {
      return await startChat(original, text, signal)
    } catch (error) {
      if (signal.aborted) return false
      if (failureStatus(error) === 401) setIdentity(null)
      else setNotice(cloudSendFailure(error))
      return false
    } finally {
      if (!signal.aborted) setSentText(null)
    }
  }

  return { draft, setDraft, sentText, notice, send }
}
