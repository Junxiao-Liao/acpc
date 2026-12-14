export type WorkerRow = { id: string; title: string; status: string; summary: string }

export function projectWorkers(events: ReadonlyArray<Record<string, unknown>>): WorkerRow[] {
  const map = new Map<string, WorkerRow>()
  for (const ev of events) {
    if (ev.kind !== 'orchestration_update' || typeof ev.update !== 'object' || ev.update === null) {
      continue
    }
    const update = ev.update as Record<string, unknown>
    const sessionId = typeof ev.session_id === 'string' ? ev.session_id : 'worker'
    if (update.sessionUpdate === 'subagent_update') {
      const id =
        (typeof update.sessionId === 'string' && update.sessionId) ||
        (typeof update.subagentId === 'string' && update.subagentId) ||
        sessionId
      const title = typeof update.title === 'string' ? update.title : id
      const stateObj =
        typeof update.state === 'object' && update.state !== null
          ? (update.state as Record<string, unknown>)
          : null
      const status =
        (stateObj && typeof stateObj.state === 'string' && stateObj.state) ||
        (typeof update.status === 'string' && update.status) ||
        'running'
      const prev = map.get(id)
      map.set(id, { id, title, status, summary: prev?.summary ?? '' })
    } else if (update.sessionUpdate === 'session_message') {
      const sender =
        typeof update.senderSessionId === 'string' ? update.senderSessionId : sessionId
      const recipient =
        typeof update.recipientSessionId === 'string' ? update.recipientSessionId : sessionId
      const target = map.has(sender) ? sender : recipient
      const content = update.content
      let text = ''
      if (Array.isArray(content) && content.length > 0 && typeof content[0]?.text === 'string') {
        text = content[0].text
      } else if (
        typeof content === 'object' &&
        content !== null &&
        typeof (content as { text?: unknown }).text === 'string'
      ) {
        text = (content as { text: string }).text
      }
      const prev = map.get(target)
      map.set(target, {
        id: target,
        title: prev?.title ?? target,
        status: prev?.status ?? 'active',
        summary: text.slice(0, 120),
      })
    }
  }
  return Array.from(map.values())
}
