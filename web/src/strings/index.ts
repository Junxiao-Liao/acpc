import { AUTH_STRINGS } from './auth'
import { CHAT_STRINGS } from './chat'
import { COMMON_STRINGS } from './common'
import { ERROR_STRINGS } from './errors'
import { FRAME_STRINGS, HOME_STRINGS, PROJECT_STRINGS, SESSION_LIST_STRINGS } from './frame'
import { REMOTE_CONTROL_STRINGS } from './remoteControl'
import { RESEARCH_STRINGS } from './research'
import { SETTINGS_STRINGS } from './settings'
import { STEP_STRINGS } from './steps'
import { WORK_STRINGS } from './works'

export { joinParts, pluralize } from './common'

export const STRINGS = {
  auth: AUTH_STRINGS,
  chat: CHAT_STRINGS,
  common: COMMON_STRINGS,
  errors: ERROR_STRINGS,
  frame: FRAME_STRINGS,
  home: HOME_STRINGS,
  projects: PROJECT_STRINGS,
  remoteControl: REMOTE_CONTROL_STRINGS,
  research: RESEARCH_STRINGS,
  sessions: SESSION_LIST_STRINGS,
  settings: SETTINGS_STRINGS,
  steps: STEP_STRINGS,
  works: WORK_STRINGS,
} as const

export type Strings = typeof STRINGS
