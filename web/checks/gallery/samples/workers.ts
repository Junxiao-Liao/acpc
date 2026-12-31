import {
  answered,
  asked,
  eventLog,
  harnessBound,
  type SampleEvent,
  type SampleStep,
} from './eventLog'

export type SampleWorker = {
  name: string
  harness: string
  model: string
  state: Record<string, unknown>
  task: string
  runs?: { command: string; output: string }
}

const WORKERS: SampleWorker[] = [
  {
    name: 'parser',
    harness: 'claude',
    model: 'claude-sonnet-5',
    state: { state: 'running' },
    task: 'Rewrite the parser of the station list so that a code is trimmed once, right where a line is read.',
  },
  {
    name: 'count-check',
    harness: 'codex',
    model: 'gpt-5.5-mini',
    state: { state: 'running' },
    task: 'Write a check that imports the same day twice with one renamed station.',
  },
  {
    name: 'history',
    harness: 'codex',
    model: 'gpt-5.5-mini',
    state: { state: 'idle', stopReason: 'end_turn' },
    task: 'List every day of the last month whose row count went down.',
  },
  {
    name: 'documentation',
    harness: 'claude',
    model: 'claude-sonnet-5',
    state: {
      state: 'queued',
      limit: { harnessId: 'claude', modelId: 'claude-sonnet-5', maxConcurrent: 1 },
    },
    task: 'Describe the format of the station list in one short page.',
  },
  {
    name: 'old-backups',
    harness: 'codex',
    model: 'gpt-5.5-mini',
    state: { state: 'idle', stopReason: 'error' },
    task: 'Read the backups of November.',
    runs: {
      command: 'tar -tzf backups/november.tar.gz',
      output:
        'backups/november/station-codes.csv\ntar: Unexpected EOF in archive\ntar: Error is not recoverable: exiting now',
    },
  },
  {
    name: 'second-look',
    harness: 'claude',
    model: 'claude-sonnet-5',
    state: { state: 'idle', stopReason: 'cancelled' },
    task: 'Read the change once more.',
  },
]

const runStatus = ({ state, runs }: SampleWorker): string =>
  state.state === 'running' ? 'in_progress' : runs === undefined ? 'completed' : 'failed'

const text = (value: string) => [{ type: 'text', text: value }]

export function workerSteps(root: string, worker: SampleWorker, index: number): SampleStep[] {
  const id = `worker-${worker.name}`
  const command = worker.runs?.command ?? 'cargo test --test import'
  const scoped = (session: string, update: Record<string, unknown>): SampleStep => ({
    kind: 'orchestration_update',
    session_id: session,
    update,
  })
  const lifecycle = (state: Record<string, unknown>) =>
    scoped(root, {
      sessionUpdate: 'subagent_update',
      sessionId: id,
      title: worker.name,
      state,
      parent_session_id: root,
      tier: 'worker',
      worker_name: worker.name,
      spawn_seq: index + 1,
      harness_id: worker.harness,
      model_id: worker.model,
      effort: 'medium',
    })
  const started = worker.state.state === 'queued' ? [] : [lifecycle({ state: 'running' })]
  return [
    ...started,
    scoped(id, {
      sessionUpdate: 'session_message',
      parent_session_id: root,
      senderSessionId: root,
      recipientSessionId: id,
      content: text(worker.task),
    }),
    ...(started.length === 0
      ? []
      : [
          scoped(id, {
            sessionUpdate: 'tool_call',
            toolCallId: `${id}-read`,
            title: 'Read import/stations.rs',
            kind: 'read',
            status: 'completed',
          }),
          scoped(id, {
            sessionUpdate: 'agent_message_chunk',
            messageId: `${id}-message`,
            content: {
              type: 'text',
              text: 'The code is stored as it stands in the file, and only the comparison trims it. I trim it where a line is read and then run the tests of the import.',
            },
          }),
          scoped(id, {
            sessionUpdate: 'tool_call',
            toolCallId: `${id}-run`,
            title: command,
            kind: 'execute',
            rawInput: { command },
            status: runStatus(worker),
            ...(worker.runs === undefined
              ? {}
              : {
                  content: [
                    { type: 'content', content: { type: 'text', text: worker.runs.output } },
                  ],
                }),
          }),
          scoped(id, {
            sessionUpdate: 'usage_update',
            used: 12_400 + index * 3_100,
            size: 200_000,
            cost: { amount: 0.06 + index * 0.02, currency: 'USD' },
          }),
        ]),
    lifecycle(worker.state),
    ...(worker.state.stopReason === 'end_turn'
      ? [
          scoped(root, {
            sessionUpdate: 'session_message',
            parent_session_id: root,
            senderSessionId: id,
            recipientSessionId: root,
            content: text(
              'Three days lost rows: 12, 13 and 14 December. On each of them one station had a new code with a trailing space.',
            ),
          }),
        ]
      : []),
  ]
}

export function workerConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'Repair the import, check it and write down the file format.'),
    answered('message-1', 'I split this into independent parts and read the results together.'),
    ...WORKERS.flatMap((worker, index) => workerSteps(sessionId, worker, index)),
  ])
}
