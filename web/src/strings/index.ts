import { ADMINISTRATION_STRINGS } from './administration'
import { AGENT_STRINGS } from './agents'
import { AUTH_STRINGS } from './auth'
import { BOARD_STRINGS } from './boards'
import { CHAT_STRINGS } from './chat'
import { COMMON_STRINGS } from './common'
import { ERROR_STRINGS } from './errors'
import { FRAME_STRINGS, HOME_STRINGS, PROJECT_STRINGS, SESSION_LIST_STRINGS } from './frame'
import { HARNESS_STRINGS } from './harnesses'
import { LAUNCHER_STRINGS } from './launcher'
import { REMOTE_CONTROL_STRINGS } from './remoteControl'
import { RESEARCH_STRINGS } from './research'
import { SETTINGS_STRINGS } from './settings'
import { STEP_STRINGS } from './steps'
import { MODEL_STRINGS, TIER_STRINGS } from './tiers'
import { WORK_STRINGS } from './works'

export { joinParts, pluralize } from './common'

export const STRINGS = {
  administration: ADMINISTRATION_STRINGS,
  agents: AGENT_STRINGS,
  auth: AUTH_STRINGS,
  boards: BOARD_STRINGS,
  chat: CHAT_STRINGS,
  common: COMMON_STRINGS,
  errors: ERROR_STRINGS,
  frame: FRAME_STRINGS,
  harnesses: HARNESS_STRINGS,
  home: HOME_STRINGS,
  launcher: LAUNCHER_STRINGS,
  models: MODEL_STRINGS,
  projects: PROJECT_STRINGS,
  remoteControl: REMOTE_CONTROL_STRINGS,
  research: RESEARCH_STRINGS,
  sessions: SESSION_LIST_STRINGS,
  settings: SETTINGS_STRINGS,
  steps: STEP_STRINGS,
  tiers: TIER_STRINGS,
  works: WORK_STRINGS,
} as const
