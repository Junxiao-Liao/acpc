export type SettingsSection =
  | 'general'
  | 'harnesses'
  | 'tiers'
  | 'models'
  | 'remote'
  | 'account'
  | 'people'
  | 'server'
  | 'log'
  | 'my-models'
  | 'shared-models'

export type Route =
  | { page: 'new' }
  | { page: 'newTemporary' }
  | { page: 'chat'; id: string }
  | { page: 'temporary'; id: string }
  | { page: 'session'; id: string; report?: string }
  | { page: 'projects' }
  | { page: 'project'; id: string }
  | { page: 'sessions' }
  | { page: 'settings'; section: SettingsSection | null }

const SETTINGS_SECTIONS: readonly SettingsSection[] = [
  'general',
  'harnesses',
  'tiers',
  'models',
  'remote',
  'account',
  'people',
  'server',
  'log',
  'my-models',
  'shared-models',
]

const EARLIER_SECTIONS: Record<string, SettingsSection> = {
  appearance: 'general',
  notifications: 'general',
}

const HOME: Route = { page: 'new' }

export function routeAddress(route: Route): string {
  switch (route.page) {
    case 'new':
      return '#/'
    case 'newTemporary':
      return '#/temporary'
    case 'session':
      return `#/session/${encodeURIComponent(route.id)}${
        route.report === undefined ? '' : `/report/${encodeURIComponent(route.report)}`
      }`
    case 'chat':
    case 'temporary':
    case 'project':
      return `#/${route.page}/${encodeURIComponent(route.id)}`
    case 'projects':
    case 'sessions':
      return `#/${route.page}`
    case 'settings':
      return route.section === null ? '#/settings' : `#/settings/${route.section}`
  }
}

function decoded(part: string | undefined): string | null {
  if (part === undefined || part === '') return null
  try {
    return decodeURIComponent(part)
  } catch {
    return null
  }
}

const settingsSection = (id: string | null): SettingsSection | null =>
  id === null
    ? null
    : (SETTINGS_SECTIONS.find((section) => section === id) ?? EARLIER_SECTIONS[id] ?? null)

function routeWithId(page: string, id: string, report: string | null): Route {
  switch (page) {
    case 'session':
      return report === null ? { page, id } : { page, id, report }
    case 'chat':
    case 'temporary':
    case 'project':
      return { page, id }
    default:
      return HOME
  }
}

export function parseRoute(hash: string): Route {
  const [page = '', rest, part, detail] = hash.replace(/^#?\/?/, '').split('/')
  const id = decoded(rest)
  if (page === 'settings') return { page, section: settingsSection(id) }
  if (id !== null) return routeWithId(page, id, part === 'report' ? decoded(detail) : null)
  if (page === 'projects' || page === 'sessions') return { page }
  return page === 'temporary' ? { page: 'newTemporary' } : HOME
}
