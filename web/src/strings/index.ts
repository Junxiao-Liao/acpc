import { AUTH_STRINGS } from './auth'
import { CHAT_STRINGS } from './chat'
import { COMMON_STRINGS } from './common'
import { ERROR_STRINGS } from './errors'
import { SETTINGS_STRINGS } from './settings'
import { WORK_STRINGS } from './works'

export { joinParts, pluralize } from './common'

export const STRINGS = {
  auth: AUTH_STRINGS,
  chat: CHAT_STRINGS,
  common: COMMON_STRINGS,
  errors: ERROR_STRINGS,
  settings: SETTINGS_STRINGS,
  works: WORK_STRINGS,
} as const

export type Strings = typeof STRINGS
