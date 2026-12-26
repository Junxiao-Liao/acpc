export type SampleEvent = { logical_session_id: string; seq: number; kind: string } & Record<
  string,
  unknown
>
export type SampleStep = { kind: string } & Record<string, unknown>
type Update = Record<string, unknown>

const text = (value: string) => ({ type: 'text', text: value })

export function eventLog(sessionId: string, steps: SampleStep[]): SampleEvent[] {
  return steps.map((step, index) => ({ logical_session_id: sessionId, seq: index + 1, ...step }))
}

export const agentUpdate = (update: Update): SampleStep => ({ kind: 'agent_update', update })

export const harnessBound = (harness: string, model: string): SampleStep => ({
  kind: 'harness_bound',
  harness_id: harness,
  model_id: model,
  session_id: `native-${harness}`,
})

export const asked = (turn: string, question: string): SampleStep => ({
  kind: 'prompt_submitted',
  text: question,
  turn_id: turn,
})

export const queued = (turn: string, question: string): SampleStep => ({
  kind: 'prompt_queued',
  text: question,
  turn_id: turn,
})

export const finished = (turn: string): SampleStep => ({
  kind: 'prompt_finished',
  turn_id: turn,
  stop_reason: 'end_turn',
})

export const failed = (turn: string, reason: string): SampleStep => ({
  kind: 'prompt_failed',
  turn_id: turn,
  reason,
})

export const permissionRequested = (
  decisionId: string,
  title: string,
  more: Record<string, unknown> = {},
): SampleStep => ({
  kind: 'permission_requested',
  card: {
    decision_id: decisionId,
    title,
    can_approve: true,
    can_deny: true,
    can_always_this_session: true,
    ...more,
  },
})

export const askedCommand = (command: string, cwd?: string) => ({
  type: 'command',
  command: { text: command },
  cwd,
})

export const askedArguments = (fields: string, tool?: string) => ({
  type: 'arguments',
  tool,
  arguments: { text: fields },
})

export const askedChange = (path: string, diff: string) => ({
  type: 'change',
  path,
  diff: { text: diff },
})

export const explained = (words: string) => ({ type: 'text', text: { text: words } })

export const permissionResolved = (decisionId: string, decision: string): SampleStep => ({
  kind: 'permission_resolved',
  decision_id: decisionId,
  decision,
})

export const permissionWithdrawn = (decisionId: string): SampleStep => ({
  kind: 'permission_withdrawn',
  decision_id: decisionId,
})

export const answered = (id: string, answer: string): SampleStep =>
  agentUpdate({ sessionUpdate: 'agent_message_chunk', messageId: id, content: text(answer) })

export const answeredWithoutId = (answer: string): SampleStep =>
  agentUpdate({ sessionUpdate: 'agent_message_chunk', content: text(answer) })

export const worksAgain: SampleStep = agentUpdate({
  sessionUpdate: 'state_update',
  state: 'running',
})

export const thought = (id: string, reasoning: string): SampleStep =>
  agentUpdate({ sessionUpdate: 'agent_thought_chunk', messageId: id, content: text(reasoning) })

export const plan = (entries: Array<[string, 'completed' | 'in_progress' | 'pending']>) =>
  agentUpdate({
    sessionUpdate: 'plan',
    entries: entries.map(([content, status]) => ({ content, status, priority: 'medium' })),
  })

export const noticed = (message: string): SampleStep =>
  agentUpdate({ sessionUpdate: 'session_notice', message })

type Tool = {
  id: string
  title: string
  kind: 'read' | 'edit' | 'execute' | 'search' | 'fetch' | 'other'
  status?: 'pending' | 'in_progress' | 'completed' | 'failed'
  path?: string
  line?: number
  input?: Record<string, unknown>
  output?: Record<string, unknown>
  content?: unknown[]
}

export const tool = ({ id, title, kind, status, path, line, input, output, content }: Tool) =>
  agentUpdate({
    sessionUpdate: 'tool_call',
    toolCallId: id,
    title,
    kind,
    status: status ?? 'completed',
    ...(path === undefined ? {} : { locations: [{ path, line }] }),
    ...(input === undefined ? {} : { rawInput: input }),
    ...(output === undefined ? {} : { rawOutput: output }),
    content: content ?? [],
  })

export const textContent = (value: string) => ({ type: 'content', content: text(value) })

export const diffContent = (path: string, oldText: string, newText: string) => ({
  type: 'diff',
  path,
  oldText,
  newText,
})

export const usage = (used: number, size: number, amount: number): SampleStep =>
  agentUpdate({ sessionUpdate: 'usage_update', used, size, cost: { amount, currency: 'USD' } })
