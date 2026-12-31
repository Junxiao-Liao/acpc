import { SAMPLE_NOW } from './catalog'
import {
  answered,
  asked,
  eventLog,
  harnessBound,
  type SampleEvent,
  type SampleStep,
} from './eventLog'
import { type SampleWorker, workerSteps } from './workers'

const MINUTE = 60_000
const RUNNING = { state: 'running' }

const worker = (name: string, harness: string, model: string, task: string): SampleWorker => ({
  name,
  harness,
  model,
  task,
  state: name === 'old-imports' ? { state: 'idle', stopReason: 'end_turn' } : RUNNING,
})

const WORKERS = [
  worker('parser', 'claude', 'claude-sonnet-5', 'Look for the cause in the parser.'),
  worker('database', 'codex', 'gpt-5.5', 'Look for the cause in the database.'),
  worker('old-imports', 'codex', 'gpt-5.5-mini', 'Compare the imports of the last weeks.'),
  worker('time-zones', 'claude', 'claude-sonnet-5', 'Look for the cause in the time zones.'),
]

const id = (name: string) => `worker-${name}`

export const SWARM_POSTS = [
  {
    from: id('old-imports'),
    text: 'Rows are lost on three days only: 12, 13 and 14 December. Every other day is complete.',
  },
  {
    from: id('parser'),
    text: '`trim_code` in `import/stations.rs` runs **after** the comparison, so a code with a trailing space counts as a new station.',
  },
  {
    from: id('database'),
    to: [id('parser')],
    text: 'Which codes have the space? I can look for them in the table.',
  },
  { from: id('parser'), to: [id('database')], text: '`KLN`, `BRM` and `HNV`.' },
  {
    from: id('time-zones'),
    text: 'The time zones are not the cause. The day of a row is the same in both files:\n\n- the night job runs at 02:00 UTC\n- no row lies between 00:00 and 02:00',
  },
  {
    from: id('database'),
    to: ['lead', id('parser')],
    text: 'All three are there twice, once with the space. The rows point to the old one.',
  },
  { from: 'user', text: 'Please leave the table as it is, I repair it tomorrow.' },
  {
    from: 'lead',
    to: [id('parser')],
    text: 'Move the trim to the place where a line is read and add a check for it.',
  },
].map((post, index, { length }) => ({
  ...post,
  number: index + 1,
  posted_at_ms: SAMPLE_NOW - (length - index) * 2 * MINUTE,
}))

export const swarmBoard = {
  name: 'swarm',
  members: ['lead', ...WORKERS.map(({ name }) => id(name))],
  posts: SWARM_POSTS.length,
}

export function swarmConversation(sessionId: string): SampleEvent[] {
  const onBoard = (part: string, fields: Record<string, unknown> = {}): SampleStep => ({
    kind: 'orchestration_update',
    session_id: sessionId,
    update: { sessionUpdate: 'board_update', board: 'swarm', part, ...fields },
  })
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', '/swarm Find out why the nightly import drops rows'),
    onBoard('opened'),
    ...WORKERS.flatMap((member, index) => [
      onBoard('joined', { member: id(member.name) }),
      ...workerSteps(sessionId, member, index),
    ]),
    ...SWARM_POSTS.map((post) => onBoard('post', post)),
    answered(
      'message-1',
      'The cause is found: a station code with a trailing space counts as a new station. `parser` repairs it now.',
    ),
  ])
}
