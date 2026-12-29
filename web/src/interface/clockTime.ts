import { STRINGS } from '../strings'

export function clockTime(at: number, now = Date.now()): string {
  const time = new Date(at)
  const isToday = time.toDateString() === new Date(now).toDateString()
  return time.toLocaleTimeString(STRINGS.common.locale, {
    hour: '2-digit',
    minute: '2-digit',
    weekday: isToday ? undefined : 'short',
  })
}
