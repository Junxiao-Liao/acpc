import type { SessionConfigChoice } from '../../hosted/types'
import { STRINGS } from '../../strings'

const NAMES: Readonly<Record<string, { name: string; description: string }>> =
  STRINGS.settings.approvalModes

const DANGEROUS = /^(bypass|yolo|bypassPermissions|full-access|danger-full-access)$/i

export const APPROVAL_MODES: readonly SessionConfigChoice[] = Object.entries(NAMES).map(
  ([value, words]) => ({ value, ...words }),
)

export const isDangerousMode = ({ value }: SessionConfigChoice): boolean => DANGEROUS.test(value)

export const namedMode = (mode: SessionConfigChoice): SessionConfigChoice => ({
  ...mode,
  ...(Object.hasOwn(NAMES, mode.value) ? NAMES[mode.value] : {}),
})
