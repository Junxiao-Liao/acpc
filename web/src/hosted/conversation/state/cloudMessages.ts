import type { ResearchRequest } from '../../../features/conversation/research/researchTypes'
import { STRINGS } from '../../../strings'
import { failureStatus, fetchAttempt, HostedError, submitCloud } from '../../catalog/api'
import type { AttemptPreview } from '../../types'

const ASK_AGAIN_AFTER_MS = 2000

export type CloudMessage = {
  text: string
  afterSeq: number
  requestId: string
  research?: ResearchRequest
}

export type SentMessage = { attempt: AttemptPreview; text: string; research?: ResearchRequest }

const firstMessages = new Map<string, SentMessage>()

export function keepFirstMessage(chat: string, message: SentMessage): void {
  firstMessages.set(chat, message)
}

export function takeFirstMessage(chat: string): SentMessage | undefined {
  const message = firstMessages.get(chat)
  firstMessages.delete(chat)
  return message
}

const mayHaveArrived = (error: unknown): boolean =>
  !(error instanceof HostedError) || error.status >= 500 || error.status === 409

async function arrivedAttempt(
  chat: string,
  requestId: string,
  failure: unknown,
  signal: AbortSignal,
): Promise<AttemptPreview> {
  for (;;) {
    try {
      return await fetchAttempt(chat, requestId, signal)
    } catch (error) {
      if (signal.aborted) throw error
      if (failureStatus(error) === 404) throw failure
      if (failureStatus(error) === 401) throw error
    }
    await new Promise((resolve) => window.setTimeout(resolve, ASK_AGAIN_AFTER_MS))
  }
}

export async function sendCloudMessage(
  chat: string,
  message: CloudMessage,
  signal: AbortSignal,
): Promise<AttemptPreview> {
  try {
    return await submitCloud(chat, message, signal)
  } catch (error) {
    if (signal.aborted || !mayHaveArrived(error)) throw error
    return await arrivedAttempt(chat, message.requestId, error, signal)
  }
}

export const sendFailure = (
  error: unknown,
  unexplained: string = STRINGS.errors.hosted.sendFailedDraftPreserved,
): string =>
  error instanceof HostedError && error.reason !== null
    ? STRINGS.errors.because(STRINGS.errors.hosted.messageNotSent, error.reason)
    : unexplained
