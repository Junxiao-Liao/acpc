export function remoteOrigin(value: unknown): string | null {
  if (typeof value !== 'string') return null
  const address = value.trim()
  let url: URL
  try {
    url = new URL(address.includes('://') ? address : `https://${address}`)
  } catch {
    return null
  }
  if (url.protocol !== 'https:' || url.pathname !== '/' || url.search !== '' || url.hash !== '')
    return null
  if (url.username !== '' || url.password !== '') return null
  return url.origin
}
