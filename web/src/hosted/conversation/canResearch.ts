import type { Conversation } from '../types'

export const canResearch = ({ kind, origin, bridge_capabilities = [] }: Conversation): boolean =>
  kind === 'work' && origin === 'local' && bridge_capabilities.includes('deep_research')
