import type { Conversation, SessionCommand } from '../types'

const COMMANDS_THAT_STEER_A_HARNESS = new Set([
  'automation',
  'btw',
  'compact',
  'config',
  'context',
  'export',
  'extension-authoring',
  'goal',
  'help',
  'init',
  'login',
  'logout',
  'model',
  'plan',
  'reload',
  'review',
  'run-workflow',
  'schedule',
  'session',
  'skills',
  'subtask',
  'swarm',
  'tree',
  'usage',
])

export const runsOnServer = ({ kind, origin }: Conversation): boolean =>
  kind !== 'work' || origin === 'hosted'

export const skillsAmong = (commands: readonly SessionCommand[]): SessionCommand[] =>
  commands.filter(({ name }) => !COMMANDS_THAT_STEER_A_HARNESS.has(name.replace(/^\/+/, '')))
