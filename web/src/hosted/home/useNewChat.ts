import { useRef } from 'react'
import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import { useResearchChoice } from '../../features/conversation/research/useResearchChoice'
import {
  draftKey,
  getDraft,
  moveDraft,
  takeDraft,
  useDraft,
} from '../../features/conversation/useDraft'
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
import { type CreatedChat, ensureCreatedChat } from './newChatCreation'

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
  const { choice: research, sendWith } = useResearchChoice(true)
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

  const startChat = async (
    text: string,
    research: ResearchRequest | undefined,
    signal: AbortSignal,
  ): Promise<Conversation | null> => {
    const created = await ensureCreatedChat({
      createdRef,
      createIdRef,
      creatingRef,
      text,
      research,
      projectId,
      signal,
    })
    if (created === null) return null
    await applyTarget(created.id, signal)
    const message = { text, afterSeq: 0, requestId: created.requestId, research }
    const attempt = await sendCloudMessage(created.id, message, signal)
    if (signal.aborted) return null
    keepFirstMessage(created.id, { attempt, text, research })
    return { kind: 'cloud', id: created.id, title: created.title }
  }

  const started = (chat: Conversation) => {
    moveDraft(draftId, draftKey(identity, 'cloud', chat.id))
    onCreated(chat, startPageIsShown(draftId))
  }

  const notStarted = (original: string, error: unknown) => {
    if (failureStatus(error) === 401) setIdentity(null)
    else tellProblem(original, sendFailure(error))
  }

  const sendAsking = async (
    textOverride: string | undefined,
    research: ResearchRequest | undefined,
  ): Promise<boolean> => {
    const original = textOverride ?? draft
    const text = original.trim()
    if (text === '' || sentText !== null) return false
    const { signal, release } = whileSignedIn()
    setFirstMessage(draftId, { sentText: text, notice: '' })
    const settle = takeDraft(draftId, original)
    try {
      const chat = await startChat(text, research, signal)
      settle(chat !== null)
      if (chat !== null) started(chat)
      return chat !== null
    } catch (error) {
      settle(false)
      if (!signal.aborted) notStarted(original, error)
      return false
    } finally {
      release()
      setFirstMessage(draftId, { sentText: null })
    }
  }

  const send = (text?: string) => sendWith((asked) => sendAsking(text, asked))

  return { draft, setDraft, sentText, notice, send, research }
}
