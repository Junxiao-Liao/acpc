export async function onRequest({ request, env, next }) {
  const incoming = new URL(request.url)
  if (!incoming.pathname.startsWith('/api/') && incoming.pathname !== '/ws') {
    return next()
  }
  let target
  try {
    target = new URL(env.ACPC_ORIGIN)
    if (
      target.protocol !== 'https:' ||
      target.username ||
      target.password ||
      target.pathname !== '/' ||
      target.search ||
      target.hash ||
      !/^[0-9a-f]{64}$/.test(env.ACPC_ORIGIN_SECRET ?? '')
    ) {
      throw new Error('Invalid origin configuration')
    }
  } catch {
    return failure(503)
  }
  target.pathname = incoming.pathname
  target.search = incoming.search
  const visitorAddress = request.headers.get('cf-connecting-ip')
  const headers = new Headers(request.headers)
  headers.delete('host')
  headers.delete('forwarded')
  headers.delete('x-acpc-visitor-address')
  for (const name of [...headers.keys()]) {
    if (name.startsWith('x-forwarded-') || name.startsWith('cf-') || name === 'x-real-ip') {
      headers.delete(name)
    }
  }
  headers.set('x-acpc-origin-secret', env.ACPC_ORIGIN_SECRET)
  if (visitorAddress !== null) headers.set('x-acpc-visitor-address', visitorAddress)
  try {
    const response = await fetch(
      new Request(target, {
        method: request.method,
        headers,
        body: request.body,
        redirect: 'manual',
        duplex: 'half',
      }),
    )
    if (response.status >= 300 && response.status < 400 && response.status !== 304) {
      return failure(502)
    }
    return response
  } catch {
    return failure(502)
  }
}

function failure(status) {
  return new Response(null, { status, headers: { 'Cache-Control': 'no-store' } })
}
