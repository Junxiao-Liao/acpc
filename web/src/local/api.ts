import type { SessionEvent } from '../hosted/types'

export type Reply<T> = { status: number; data: T | null }
export type Summary = { id: string; cwd: string; created_at_ms: number }
export type Harness = { id: string }
export type PromptAccepted = { turn_id: string }

export type LocalApi = {
  harnesses: () => Promise<Reply<Harness[]>>
  sessions: () => Promise<Reply<Summary[]>>
  create: (harness: string) => Promise<Reply<{ id: string }>>
  resume: (id: string) => Promise<Reply<{ id: string }>>
  release: (id: string) => Promise<Reply<null>>
  events: (id: string, afterSeq: number) => Promise<Reply<SessionEvent[]>>
  prompt: (id: string, text: string) => Promise<Reply<PromptAccepted>>
}

declare global {
  interface Window {
    acpcLocal?: LocalApi
  }
}

export function requireSuccess<T>(reply: Reply<T>): Reply<T> {
  if (reply.status < 200 || reply.status >= 300) throw new Error('The local host did not accept the request.')
  return reply
}

export function requireData<T>(reply: Reply<T>): T {
  if (reply.data === null) throw new Error('The local host did not answer as expected.')
  return reply.data
}

export type { SessionEvent }
