import assert from 'node:assert/strict'
import { onRequest } from './_middleware.js'

const page = 'https://demo.pages.dev'
const secret = 'a'.repeat(64)
const env = { ACPC_ORIGIN: 'https://origin.example.test', ACPC_ORIGIN_SECRET: secret }
const dispatch = (path, init, config = env) =>
  onRequest({
    request: new Request(page + path, init),
    env: config,
    next: () => new Response('static asset'),
  })
const upstream = new Response(new ReadableStream(), {
  headers: {
    'content-type': 'text/event-stream',
    'set-cookie': '__Host-acpc=fixture; Secure; Path=/',
  },
})
let received
globalThis.fetch = async (request) => {
  received = request
  return upstream
}

assert.equal(await (await dispatch('/style.css')).text(), 'static asset')
assert.equal(
  (await dispatch('/api/cloud/chats', {}, { ...env, ACPC_ORIGIN: 'http://origin.example.test' }))
    .status,
  503,
)
assert.equal(received, undefined)
const response = await dispatch('/api/chat/stream?after_seq=4', {
  headers: {
    origin: page,
    cookie: '__Host-acpc=fixture',
    authorization: 'Bearer fixture',
    'last-event-id': '5',
    forwarded: 'host=untrusted.example',
    'x-forwarded-host': 'untrusted.example',
    'cf-connecting-ip': '192.0.2.3',
    'x-acpc-origin-secret': 'untrusted',
    'x-acpc-visitor-address': '198.51.100.7',
  },
})
assert.equal(response, upstream)
assert.equal(received.url, 'https://origin.example.test/api/chat/stream?after_seq=4')
assert.equal(received.redirect, 'manual')
assert.equal(received.headers.get('origin'), page)
assert.equal(received.headers.get('cookie'), '__Host-acpc=fixture')
assert.equal(received.headers.get('authorization'), 'Bearer fixture')
assert.equal(received.headers.get('last-event-id'), '5')
assert.equal(received.headers.get('x-acpc-origin-secret'), secret)
assert.equal(received.headers.get('x-acpc-visitor-address'), '192.0.2.3')
for (const header of ['forwarded', 'x-forwarded-host', 'cf-connecting-ip']) {
  assert.equal(received.headers.get(header), null)
}
await dispatch('/api/auth/otp/request', {
  method: 'POST',
  body: '{"email":"test@example.test"}',
  headers: { 'x-acpc-visitor-address': '198.51.100.7' },
})
assert.equal(received.headers.get('x-acpc-visitor-address'), null)
assert.equal(received.method, 'POST')
assert.equal(await received.text(), '{"email":"test@example.test"}')
await dispatch('/ws', { headers: { upgrade: 'websocket' } })
assert.equal(received.url, 'https://origin.example.test/ws')
assert.equal(received.headers.get('upgrade'), 'websocket')

let requests = 0
globalThis.fetch = async (request) => {
  requests += 1
  assert.equal(request.redirect, 'manual')
  return Response.redirect('https://untrusted.example')
}
const redirected = await dispatch('/api/auth/session')
assert.equal(redirected.status, 502)
assert.equal(redirected.headers.get('location'), null)
assert.equal(redirected.headers.get('cache-control'), 'no-store')
assert.equal(requests, 1)
