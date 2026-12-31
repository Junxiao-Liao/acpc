import { MODELS, SAMPLE_NOW } from './catalog'

const HOUR = 3_600_000
const uuid = (index: number) => `99999999-0000-4000-8000-${String(index).padStart(12, '0')}`

export const SESSION_IDS = {
  repair: uuid(1),
  running: uuid(2),
  approval: uuid(3),
  workers: uuid(4),
  question: uuid(5),
  failed: uuid(6),
  several: uuid(9),
  longCode: uuid(10),
  thinking: uuid(11),
} as const

export const RESEARCH_SESSION = uuid(20)

const session = (
  id: string,
  title: string,
  harness: string,
  age: number,
  active: boolean,
  working = false,
  cwd = '/home/reader/import',
) => ({
  id,
  title,
  harness,
  active,
  working,
  cwd,
  created_at_ms: SAMPLE_NOW - age - HOUR / 4,
  last_activity_ms: SAMPLE_NOW - age,
})

export const SESSIONS = [
  session(
    SESSION_IDS.repair,
    'Find out why the nightly import drops rows whose station code changed between two runs',
    'codex',
    HOUR / 2,
    true,
  ),
  session(SESSION_IDS.running, 'Repair the import', 'codex', HOUR, true, true),
  session(SESSION_IDS.approval, 'Release to the build server', 'codex', 2 * HOUR, true),
  session(SESSION_IDS.workers, 'Split the parser work', 'claude', 3 * HOUR, true, true),
  session(SESSION_IDS.several, 'Trim the station codes', 'claude', 5 * HOUR, true),
  session(SESSION_IDS.question, 'Weekly report', 'claude', 27 * HOUR, true),
  session(SESSION_IDS.failed, 'Compare the two timetables', 'claude', 70 * HOUR, false),
  session(SESSION_IDS.longCode, 'The nightly job as a script', 'codex', 90 * HOUR, false),
  session(SESSION_IDS.thinking, 'Rows lost at night', 'codex', 100 * HOUR, true, true),
  session(
    uuid(7),
    'Names for the staff pages',
    'gemini',
    200 * HOUR,
    false,
    false,
    '/home/reader/work/staff-pages',
  ),
  session(uuid(8), 'Read the change of November once more', 'codex', 900 * HOUR, false),
]

export const researchSession = session(
  RESEARCH_SESSION,
  'A talk about school streets',
  'claude',
  HOUR / 4,
  true,
)

export const SWARM_SESSION = uuid(21)

export const swarmSession = session(
  SWARM_SESSION,
  'Why the import drops rows',
  'claude',
  HOUR / 4,
  true,
  true,
)

const level = (value: string, name: string) => ({ value, name })
const LEVELS = [level('low', 'Low'), level('medium', 'Medium'), level('high', 'High')]

const harness = (id: string, command: string, models: unknown[], consumer: boolean) => ({
  id,
  command,
  args: [],
  env: {},
  login: consumer ? { command, args: ['login'] } : null,
  consumer_subscription: consumer,
  default_model: null,
  installed: true,
  models,
  effort_options: LEVELS,
  model_effort_options: {},
})

const answers = (models: number, signIn = false) => ({
  ok: true,
  protocol_version: 'v1',
  agent_name: null,
  agent_version: null,
  summary: `${models} models`,
  sign_in_required: signIn,
})

export const PROBES: Record<string, unknown> = {
  'codex-acp': answers(4),
  'claude-code-acp': answers(3),
  gemini: answers(1, true),
  'qwen-code': { ok: false, error: 'The process ended before it answered: node 20 is too old' },
}

export const HARNESSES = [
  harness('codex', 'codex-acp', MODELS, true),
  harness(
    'claude',
    'claude-code-acp',
    [
      { id: 'claude-opus-5', name: 'Claude Opus 5', description: 'Hard problems' },
      { id: 'claude-sonnet-5', name: 'Claude Sonnet 5' },
      { id: 'claude-haiku-5', name: 'Claude Haiku 5' },
    ],
    true,
  ),
  {
    ...harness('gemini', 'gemini', [{ id: 'gemini-4-pro', name: 'Gemini 4 Pro' }], false),
    args: ['--experimental-acp'],
    login: { command: 'gemini', args: ['login'] },
  },
]

export const MORE_HARNESSES = [
  ...HARNESSES,
  harness('qwen-code', 'qwen-code', [], false),
  { ...harness('goose', 'goose', [], false), args: ['acp'], installed: false },
]

const agent = (id: string, name: string, description: string, installed: boolean) => ({
  id,
  name,
  version: '1.4.2',
  description,
  repository: 'https://example.test/agent',
  website: null,
  resolution: installed
    ? { kind: 'local_binary', command: id, args: [] }
    : {
        kind: 'package_runner',
        runner: 'npx',
        package: `@example/${id}`,
        command: 'npx',
        args: [`@example/${id}`],
        runner_available: true,
      },
})

export const REGISTRY = {
  synced_at_ms: SAMPLE_NOW - 3 * HOUR,
  agents: [
    agent('opencode', 'OpenCode', 'Open source coding agent for the terminal', true),
    agent('codex', 'Codex', 'Coding agent of OpenAI', true),
    agent('goose', 'Goose', 'Extensible agent that runs on your computer', false),
    agent('qwen-code', 'Qwen Code', 'Coding agent for Qwen models', false),
  ],
}

const candidate = (
  harness_id: string,
  model_id: string,
  effort: string,
  intelligence: number,
  note: string | null = null,
) => ({
  harness_id,
  model_id,
  effort,
  intelligence,
  note,
})

export const TIER_SETUP = {
  tier_mode: 'two_tier',
  lead_harness: 'claude',
  lead_model: 'claude-opus-5',
  lead_effort: 'high',
  middle_candidates: [candidate('claude', 'claude-opus-5', 'medium', 9)],
  worker_candidates: [
    candidate('codex', 'gpt-5.5', 'high', 9),
    candidate('claude', 'claude-sonnet-5', 'medium', 7),
    candidate('codex', 'gpt-5.5-mini', 'low', 5, 'Use for exploration'),
  ],
  concurrency_limits: [{ harness_id: 'claude', model_id: 'claude-sonnet-5', max_concurrent: 1 }],
  delegation_policy: 'flexible',
  delegation_timeout_secs: 0,
  delegation_include_session_brief: true,
  allow_automated_workers: true,
}

export const SETTINGS = {
  ...TIER_SETUP,
  theme: 'auto',
  approval_mode: 'manual',
  handoff: null,
  additional_directories: [],
  storage: {},
}
