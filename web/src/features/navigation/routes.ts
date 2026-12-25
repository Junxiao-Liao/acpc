export type SettingsSection =
  'appearance' | 'harnesses' | 'tiers' | 'models' | 'notifications' | 'account'

export type Route =
  | { page: 'new' }
  | { page: 'newTemporary' }
  | { page: 'chat'; id: string }
  | { page: 'temporary'; id: string }
  | { page: 'session'; id: string }
  | { page: 'projects' }
  | { page: 'project'; id: string }
  | { page: 'sessions' }
  | { page: 'settings'; section: SettingsSection | null }

const SETTINGS_SECTIONS: readonly SettingsSection[] = [
  'appearance',
  'harnesses',
  'tiers',
  'models',
  'notifications',
  'account',
]

const HOME: Route = { page: 'new' }

export function routeAddress(route: Route): string {
  switch (route.page) {
    case 'new':
      return '#/'
    case 'newTemporary':
      return '#/temporary'
    case 'chat':
    case 'temporary':
    case 'session':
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

function routeWithId(page: string, id: string): Route {
  switch (page) {
    case 'chat':
    case 'temporary':
    case 'session':
    case 'project':
      return { page, id }
    default:
      return HOME
  }
}

export function parseRoute(hash: string): Route {
  const [page = '', rest] = hash.replace(/^#?\/?/, '').split('/')
  const id = decoded(rest)
  if (page === 'settings')
    return { page, section: SETTINGS_SECTIONS.find((section) => section === id) ?? null }
  if (id !== null) return routeWithId(page, id)
  if (page === 'projects' || page === 'sessions') return { page }
  return page === 'temporary' ? { page: 'newTemporary' } : HOME
}
