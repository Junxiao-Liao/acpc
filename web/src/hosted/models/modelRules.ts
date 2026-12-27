const escaped = (text: string): string => text.replace(/[.+?^${}()|[\]\\]/g, '\\$&')

export const isPattern = (rule: string): boolean => rule.includes('*')

export function matcherOf(rule: string): (model: string) => boolean {
  if (!isPattern(rule)) return (model) => model === rule
  const pattern = new RegExp(`^${rule.split('*').map(escaped).join('.*')}$`)
  return (model) => pattern.test(model)
}

export const matchesOf = (rule: string, models: readonly string[]): number =>
  models.filter(matcherOf(rule)).length

const FREE = ':free'

export function freeRuleOf(models: readonly string[]): string | null {
  const free = models.find((model) => model.endsWith(FREE))
  return free === undefined ? null : `${free.split('/')[0]}/*${FREE}`
}
