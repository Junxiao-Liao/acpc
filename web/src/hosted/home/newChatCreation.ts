import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import { STRINGS } from '../../strings'
import { createChat } from '../catalog/api'

export type CreatedChat = {
  id: string
  requestId: string
  text: string
  title: string
  research?: ResearchRequest
}

function suggestedChatTitle(text: string): string {
  return text.split(/\s+/).filter(Boolean).slice(0, 7).join(' ').slice(0, 80)
}

export async function ensureCreatedChat(params: {
  createdRef: { current: CreatedChat | null }
  createIdRef: { current: string | null }
  creatingRef: { current: boolean }
  text: string
  research: ResearchRequest | undefined
  projectId: string | null
  signal: AbortSignal
}): Promise<CreatedChat | null> {
  const existing = params.createdRef.current
  if (existing !== null) {
    if (existing.text === params.text && existing.research === params.research) return existing
    const updated = {
      ...existing,
      requestId: crypto.randomUUID(),
      text: params.text,
      research: params.research,
    }
    params.createdRef.current = updated
    return updated
  }
  if (params.creatingRef.current) return null
  params.creatingRef.current = true
  try {
    if (params.createIdRef.current === null) params.createIdRef.current = crypto.randomUUID()
    const requestedTitle = suggestedChatTitle(params.text) || STRINGS.works.newChat.defaultTitle
    const chat = await createChat(
      requestedTitle,
      params.projectId,
      params.createIdRef.current,
      params.signal,
    )
    if (params.signal.aborted) return null
    const created = {
      id: chat.id,
      requestId: crypto.randomUUID(),
      text: params.text,
      research: params.research,
      title: chat.title ?? requestedTitle,
    }
    params.createdRef.current = created
    return created
  } finally {
    params.creatingRef.current = false
  }
}
