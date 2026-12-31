import { LONG_TITLE } from './texts'

export const SAMPLE_NOW = Date.UTC(2026, 11, 16, 15, 30)
const MINUTE = 60_000
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR
const ago = (milliseconds: number) => SAMPLE_NOW - milliseconds

export const SAMPLE_NAME = 'reader'

const uuid = (group: string, index: number) =>
  `${group}-0000-4000-8000-${String(index).padStart(12, '0')}`

export const PROJECTS = [
  {
    id: uuid('aaaaaaaa', 1),
    title: 'Nightly import',
    instructions:
      'Rows are never dropped silently. Name the file and the line when you quote code, and keep answers short.',
    default_harness: 'codex',
    default_model: 'gpt-5.5',
    created_at_ms: ago(3 * DAY),
  },
  {
    id: uuid('aaaaaaaa', 2),
    title: 'Timetable website and the pages for station staff',
    instructions: '',
    created_at_ms: ago(12 * DAY),
  },
  {
    id: uuid('aaaaaaaa', 3),
    title: 'Reading notes',
    instructions: 'Quote the page number.',
    created_at_ms: ago(40 * DAY),
  },
]

export const PROJECT_FILES = [
  {
    id: uuid('ffffffff', 1),
    project_id: PROJECTS[0].id,
    name: 'station-codes.csv',
    content: [
      'code;name;renamed',
      'HRB;Harbour;2024-03-01',
      'OLD;Old Town, North;2019-11-18',
      'UNI;University;',
      'AIR;Airport;2021-06-07',
    ].join('\n'),
    created_at_ms: ago(2 * DAY),
  },
  {
    id: uuid('ffffffff', 2),
    project_id: PROJECTS[0].id,
    name: 'How the import decides that a row was removed.md',
    content: '# Removed rows\n',
    created_at_ms: ago(3 * DAY),
  },
]

export const CHAT_IDS = {
  repair: uuid('cccccccc', 1),
  failed: uuid('cccccccc', 2),
  artifact: uuid('cccccccc', 3),
  empty: uuid('cccccccc', 4),
} as const

const chat = (id: string, title: string, age: number, project: number | null = null) => ({
  id,
  title,
  project_id: project === null ? null : PROJECTS[project].id,
  created_at_ms: ago(age),
})

export const CHATS = [
  chat(CHAT_IDS.repair, LONG_TITLE, 20 * MINUTE, 0),
  chat(CHAT_IDS.failed, 'Compare the two timetables', 2 * HOUR, 1),
  chat(CHAT_IDS.artifact, 'A small page with the rows per run', 5 * HOUR),
  chat(CHAT_IDS.empty, 'Weekly report', 21 * HOUR),
  chat(uuid('cccccccc', 5), 'Which stations were renamed?', 26 * HOUR, 0),
  chat(uuid('cccccccc', 6), 'Explain the row counts of November', 3 * DAY, 0),
  chat(uuid('cccccccc', 7), 'Names for the staff pages', 5 * DAY, 1),
  chat(uuid('cccccccc', 8), 'A shorter introduction', 9 * DAY),
  chat(uuid('cccccccc', 9), 'Notes on chapter four', 41 * DAY, 2),
]

export const SECRET_ID = uuid('eeeeeeee', 1)
export const DECISION_ID = uuid('dddddddd', 1)
export const QUESTION_ID = uuid('dddddddd', 2)

export const WORK_IDS = {
  running: uuid('bbbbbbbb', 1),
  approval: uuid('bbbbbbbb', 2),
  workers: uuid('bbbbbbbb', 3),
  question: uuid('bbbbbbbb', 4),
  offline: uuid('bbbbbbbb', 5),
  changed: uuid('bbbbbbbb', 6),
  swarm: uuid('bbbbbbbb', 7),
} as const

export const MODELS = [
  {
    id: 'gpt-5.5',
    name: 'GPT-5.5',
    description: 'Best for long coding work',
  },
  { id: 'gpt-5.5-mini', name: 'GPT-5.5 mini', description: 'Fast and inexpensive' },
  { id: 'gpt-5.4-codex', name: 'GPT-5.4 Codex' },
]

const CLAUDE_MODELS = [
  { id: 'claude-opus-5', name: 'Claude Opus 5' },
  { id: 'claude-sonnet-5', name: 'Claude Sonnet 5' },
  { id: 'claude-haiku-5', name: 'Claude Haiku 5' },
]

const EFFORTS = ['low', 'medium', 'high', 'xhigh'].map((value) => ({
  value,
  name: value === 'xhigh' ? 'Extra high' : `${value[0].toUpperCase()}${value.slice(1)}`,
}))

const CONTROLS = {
  models: MODELS,
  current_model: 'gpt-5.5',
  model_config_id: 'model',
  config_options: [
    {
      id: 'effort',
      name: 'Effort',
      category: 'thought_level',
      kind: { type: 'select', current_value: 'high', options: EFFORTS },
    },
    {
      id: 'mode',
      name: 'Mode',
      category: 'mode',
      kind: {
        type: 'select',
        current_value: 'manual',
        options: [
          { value: 'manual', name: 'Manual', description: 'Prompt before tool actions' },
          {
            value: 'allow_edits',
            name: 'Allow Edits',
            description: 'Auto-approve workspace file edits; prompt on commands',
          },
          {
            value: 'auto',
            name: 'Auto',
            description: 'Delegate ordinary decisions to native Auto when available',
          },
          {
            value: 'bypass',
            name: 'Bypass / Yolo',
            description: 'Auto-approve all permission requests without prompting',
          },
        ],
      },
    },
  ],
  commands: [
    { name: 'review', description: 'Review the current changes', input_hint: 'what to look at' },
    { name: 'compact', description: 'Shorten the conversation so far' },
    { name: 'init', description: 'Write a guide for this folder' },
  ],
  takes_input_during_turn: false,
}

export const controlsOf = (harness: string | undefined) =>
  harness === 'claude'
    ? {
        ...CONTROLS,
        models: CLAUDE_MODELS,
        current_model: CLAUDE_MODELS[0].id,
        takes_input_during_turn: true,
      }
    : CONTROLS

const OLDER_CAPABILITIES = ['set_mode', 'file_search', 'snapshot']
const CAPABILITIES = [...OLDER_CAPABILITIES, 'deep_research']

type Bridge = { computer?: string; working?: boolean; bridge_capabilities?: string[] }

const work = (
  id: string,
  title: string,
  cwd: string,
  harness: string,
  origin: 'local' | 'hosted',
  active: boolean,
  age: number,
  { computer, working = false, bridge_capabilities = CAPABILITIES }: Bridge = {},
) => ({
  id,
  title,
  harness,
  cwd,
  origin,
  active,
  computer,
  working,
  created_at_ms: ago(age + HOUR),
  last_activity_ms: ago(age),
  controls: controlsOf(harness),
  bridge_capabilities,
})

const LAPTOP = { computer: 'reading-laptop' }
const DESK = { computer: 'desk-pc' }

export const WORKS = [
  work(
    WORK_IDS.running,
    'Repair the import',
    '/home/reader/import',
    'codex',
    'local',
    true,
    60_000,
    {
      ...LAPTOP,
      working: true,
    },
  ),
  work(
    WORK_IDS.approval,
    'Release to the build server',
    '/home/reader/import',
    'codex',
    'local',
    true,
    2 * HOUR,
    LAPTOP,
  ),
  work(
    WORK_IDS.workers,
    'Split the parser work',
    '/home/reader/timetables',
    'claude',
    'local',
    true,
    3 * HOUR,
    { ...DESK, working: true, bridge_capabilities: OLDER_CAPABILITIES },
  ),
  work(
    WORK_IDS.changed,
    LONG_TITLE,
    '/home/reader/timetables',
    'claude',
    'local',
    true,
    5 * HOUR,
    DESK,
  ),
  work(
    WORK_IDS.swarm,
    'Why the import drops rows',
    '/home/reader/import',
    'claude',
    'local',
    true,
    6 * HOUR,
    { ...LAPTOP, bridge_capabilities: [...CAPABILITIES, 'swarm'] },
  ),
  work(WORK_IDS.question, 'Weekly report', '/srv/work/report', 'claude', 'hosted', true, 4 * HOUR),
  work(
    WORK_IDS.offline,
    'Clean up old backups',
    '/home/reader/backups',
    'codex',
    'local',
    false,
    2 * DAY,
    LAPTOP,
  ),
]

export const ATTENTION = [
  {
    kind: 'work',
    id: WORK_IDS.approval,
    decision_id: DECISION_ID,
    type: 'permission',
    origin: null,
  },
  {
    kind: 'work',
    id: WORK_IDS.question,
    decision_id: QUESTION_ID,
    type: 'form',
    origin: null,
  },
]

export const TARGETS = {
  targets: [
    { harness: 'codex', models: MODELS.map((model) => model.id), default_model: 'gpt-5.5' },
    {
      harness: 'claude',
      models: CLAUDE_MODELS.map((model) => model.id),
      default_model: 'claude-opus-5',
    },
  ],
  harness: 'codex',
  model: 'gpt-5.5',
  source: 'host',
  effort: null,
  effort_options: EFFORTS,
  current_effort: 'high',
}
