import type { Page } from '@playwright/test'

import { openDetails } from './actions'
import { sessionEvent } from './api'

type Fields = Record<string, unknown>

export function workerHistory(root: string) {
  const update = (seq: number, scope: string, value: Fields) =>
    sessionEvent(root, seq, { kind: 'orchestration_update', session_id: scope, update: value })
  return {
    update,
    worker: (seq: number, id: string, name: string, spawnSeq: number, state: Fields, more = {}) =>
      update(seq, root, {
        sessionUpdate: 'subagent_update',
        sessionId: id,
        title: name,
        state,
        parent_session_id: root,
        tier: 'worker',
        worker_name: name,
        spawn_seq: spawnSeq,
        ...more,
      }),
    message: (
      seq: number,
      scope: string,
      sender: string,
      recipient: string,
      text: string,
      parent = root,
      more: Fields = {},
    ) =>
      update(seq, scope, {
        sessionUpdate: 'session_message',
        parent_session_id: parent,
        senderSessionId: sender,
        recipientSessionId: recipient,
        content: [{ type: 'text', text }],
        ...more,
      }),
    chunk: (seq: number, scope: string, messageId: string, text: string) =>
      update(seq, scope, {
        sessionUpdate: 'agent_message_chunk',
        messageId,
        content: { type: 'text', text },
      }),
    usage: (seq: number, scope: string, used: number, cost: number | null, more: Fields) =>
      update(seq, scope, {
        sessionUpdate: 'usage_update',
        used,
        size: 1000,
        cost: cost === null ? null : { amount: cost, currency: 'USD' },
        ...more,
      }),
  }
}

export async function openWorkerRows(page: Page) {
  const details = await openDetails(page)
  return details.getByRole('region', { name: 'Workers of this conversation' }).getByRole('listitem')
}
