import { readFile } from 'node:fs/promises'
import path from 'node:path'
import { chromium } from '@playwright/test'

const dist = path.resolve(process.argv[2] ?? 'dist')
const chat = { id: '219b6d39-8cad-4129-b04e-62424812ea6a', title: 'Field journal', project_id: null, created_at_ms: 1 }
const base = `/api/cloud/chats/${chat.id}`
const origin = 'https://desk.invalid'

function event(seq, count, large) {
  const record = { logical_session_id: chat.id, seq }
  const offset = (seq - 1) % 10
  if (offset === 0) return { ...record, kind: 'prompt_submitted', text: `Notes on sample ${seq}` }
  if (offset === 9) return { ...record, kind: 'prompt_finished' }
  const text = seq === count - 1
    ? (large ? '\n\n## Details\n\n- A sample **point**\n\n```js\nconst x = 123\n```\n'.repeat(1000) : '') + 'LatestSample'
    : offset === 1 ? '**Observation**\n\n' : 'A short fragment. '
  return { ...record, kind: 'agent_update', update: {
    sessionUpdate: 'agent_message_chunk', messageId: String(Math.floor((seq - 1) / 10)), content: { type: 'text', text },
  } }
}

async function sample(browser, width, height, count, large = false) {
  const page = await browser.newPage({ viewport: { width, height }, serviceWorkers: 'block' })
  page.setDefaultTimeout(7500)
  await page.addInitScript(() => {
    window.EventSource = class extends EventTarget {
      static OPEN = 1
      readyState = 1
      constructor(url) {
        super()
        this.url = url
        queueMicrotask(() => {
          this.onopen?.(new Event('open'))
          this.dispatchEvent(new Event('open'))
          if (url.endsWith('/changes')) {
            const type = url.includes('/catalog/') ? 'catalog_changed' : 'live_changed'
            this.dispatchEvent(new MessageEvent(type, { data: '{}' }))
          }
        })
      }
      close() { this.readyState = 2 }
    }
  })
  let historyBytes = 0
  let pages = 0
  const send = (route, data) => {
    const body = JSON.stringify(data)
    historyBytes += Buffer.byteLength(body)
    pages++
    return route.fulfill({ contentType: 'application/json', body })
  }
  await page.route('**/*', async route => {
    const url = new URL(route.request().url())
    const key = url.pathname
    if (url.origin !== origin) return route.abort()
    if (!key.startsWith('/api/')) {
      const asset = path.resolve(dist, key === '/' ? 'index.html' : key.slice(1))
      if (!asset.startsWith(dist + path.sep)) return route.abort()
      const contentType = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html' }[path.extname(asset)]
      return route.fulfill({ body: await readFile(asset), contentType })
    }
    if (key === '/api/auth/session') return route.fulfill({ json: { email: 'field@example.test' } })
    if (key === '/api/cloud/chats') return route.fulfill({ json: [chat] })
    if (key.endsWith('/targets')) return route.fulfill({ json: {
      targets: [{ harness: 'Field', models: ['Writer'], default_model: 'Writer' }],
      harness: 'Field', model: 'Writer', source: 'host',
    } })
    if (['/api/cloud/projects', '/api/works', `${base}/research`, '/api/attention'].includes(key)) return route.fulfill({ json: [] })
    if (key === `${base}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? '0')
      return send(route, Array.from({ length: Math.min(count - after, 96) }, (_, n) => event(after + n + 1, count, large)))
    }
    if (key === `${base}/history`) {
      const floor = Math.max(1, count - 119)
      return send(route, { version: 1, logical_session_id: chat.id, floor, head: count,
        before: null, state: [],
        events: Array.from({ length: count - floor + 1 }, (_, n) => event(floor + n, count, large)) })
    }
    if (route.request().headers().accept?.includes('text/event-stream')) {
      return route.fulfill({ contentType: 'text/event-stream', body: 'retry: 60000\n: connected\n\n' })
    }
    return route.fulfill({ status: 404 })
  })
  try {
    await page.goto(origin)
    const entry = page.getByRole('button', { name: chat.title, exact: true })
    if (!await entry.waitFor({ timeout: 900 }).then(() => true, () => false)) {
      const menu = page.getByRole('button', { name: /^(menu|open navigation|conversations|open conversations)$/i }).first()
      if (await menu.isVisible() && width < 700) await menu.click()
    }
    await entry.waitFor()
    await page.evaluate(() => {
      document.addEventListener('click', () => {
        const started = performance.now()
        const observer = new MutationObserver(() => {
          const pane = document.querySelector('.transcript-scroll')
          if (!pane?.textContent.includes('LatestSample')) return
          observer.disconnect()
          requestAnimationFrame(() => requestAnimationFrame(() => {
            window.tailMs = Math.round(performance.now() - started)
          }))
        })
        observer.observe(document.body, { childList: true, subtree: true, characterData: true })
      }, { once: true, capture: true })
    })
    await entry.click()
    await page.waitForFunction(() => Number.isFinite(window.tailMs)).catch(() => {})
    const layout = await page.evaluate(() => {
      const pane = document.querySelector('.transcript-scroll')
      const rect = pane?.getBoundingClientRect()
      const visibleHeight = rect ? Math.max(0, Math.min(innerHeight, rect.bottom) - Math.max(0, rect.top)) : 0
      return {
        tailMs: window.tailMs ?? null,
        readingFraction: Math.round(visibleHeight * 1000 / innerHeight) / 1000,
        rows: document.querySelectorAll('[aria-label="Transcript"] > li').length,
        overflow: document.documentElement.scrollWidth - innerWidth,
      }
    })
    console.log(JSON.stringify({ width, height, count, large, pages, historyBytes, ...layout }))
    if (process.env.DESK_TRACE_DIR && count === 100 && !large) {
      await page.screenshot({ path: path.join(process.env.DESK_TRACE_DIR, `desk-${width}.png`) })
    }
  } finally {
    await page.close()
  }
}

const browser = await chromium.launch()
try {
  for (const size of [[1280, 800], [390, 844], [320, 640]]) await sample(browser, ...size, 100)
  for (const count of [10000, 100000]) await sample(browser, 1280, 800, count)
  await sample(browser, 1280, 800, 100, true)
} finally {
  await browser.close()
}
