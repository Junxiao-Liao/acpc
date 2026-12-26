import type { Agent } from '../../features/models/agentNames'
import type { SessionModel } from '../types'
import type { NextTurnSettings } from './modelEffort'

export type NextTurnAgent = Agent & { effort?: string }

export function agentOfNextTurn(
  now: Agent,
  next: NextTurnSettings | undefined,
  models: readonly SessionModel[] = [],
): NextTurnAgent | undefined {
  if (next === undefined) return undefined
  const { harness, model, effort } = next
  if (harness === undefined && model === undefined && effort === undefined) return undefined
  const givenName = models.find(({ id }) => id === model)?.name
  if (harness !== undefined) return { harness, model, givenName, effort }
  return model === undefined ? { ...now, effort } : { ...now, model, givenName, effort }
}
