import type { Session } from 'electron'

const WRITE_TEXT = 'clipboard-sanitized-write'

const belongsTo = (address: string, origin: string): boolean =>
  address === origin || address.startsWith(`${origin}/`)

export function allowCopyAndSave(pageSession: Session, origin: string): void {
  pageSession.setPermissionCheckHandler(
    (_contents, permission, requestingOrigin, { isMainFrame }) =>
      permission === WRITE_TEXT && isMainFrame && belongsTo(requestingOrigin, origin),
  )
  pageSession.setPermissionRequestHandler(
    (_contents, permission, reply, { isMainFrame, requestingUrl }) =>
      reply(permission === WRITE_TEXT && isMainFrame && belongsTo(requestingUrl, origin)),
  )
  pageSession.on('will-download', (event, item) => {
    if (!belongsTo(item.getURL(), `blob:${origin}`)) event.preventDefault()
  })
}
