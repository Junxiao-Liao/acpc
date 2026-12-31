import type { Conversation } from '../types'

export const canResearch = ({ kind, bridge_capabilities = [] }: Conversation): boolean =>
  kind !== 'work' || bridge_capabilities.includes('deep_research')

export const canSwarm = ({ kind, bridge_capabilities = [] }: Conversation): boolean =>
  kind === 'work' && bridge_capabilities.includes('swarm')
