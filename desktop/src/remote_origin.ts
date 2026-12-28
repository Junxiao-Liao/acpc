const HAS_SCHEME = /^[a-z0-9+.-]*:\/\//i
const THIS_COMPUTER = /^(localhost|127(\.\d+){3}|\[::1\])$/

export function remoteOrigin(value: unknown): string | null {
  if (typeof value !== 'string') return null
  const typed = value.trim()
  const address = HAS_SCHEME.test(typed) ? typed : `https://${typed}`
  if (!URL.canParse(address)) return null
  const { protocol, hostname, origin, username, password } = new URL(address)
  const isProtected =
    protocol === 'https:' || (protocol === 'http:' && THIS_COMPUTER.test(hostname))
  return isProtected && username === '' && password === '' ? origin : null
}
