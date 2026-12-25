import { parseRoute } from '../../../navigation/routes'
import { goTo } from '../../../navigation/useRoute'

export function openReport(turnId: string): void {
  const route = parseRoute(window.location.hash)
  if (route.page === 'session') goTo({ ...route, report: turnId })
}
