const fs = require('node:fs')
const path = require('node:path')
const { app } = require('electron')

function cachePath() {
  return path.join(app.getPath('userData'), 'cloud-cache.json')
}

function readCloudCache() {
  try {
    const raw = fs.readFileSync(cachePath(), 'utf8')
    const parsed = JSON.parse(raw)
    if (parsed && typeof parsed === 'object' && Array.isArray(parsed.projects) && Array.isArray(parsed.chats)) {
      return parsed
    }
  } catch {}
  return { origin: null, synced_at_ms: null, projects: [], chats: [] }
}

function writeCloudCache(snapshot) {
  try {
    const file = cachePath()
    fs.mkdirSync(path.dirname(file), { recursive: true })
    const tmp = `${file}.tmp`
    fs.writeFileSync(tmp, JSON.stringify(snapshot, null, 2), { mode: 0o600 })
    fs.renameSync(tmp, file)
  } catch {}
}

async function syncFromRemoteSession(remoteSession, origin) {
  try {
    const [projRes, chatRes] = await Promise.all([
      remoteSession.fetch(`${origin}/api/cloud/projects?limit=100`, { cache: 'no-store' }),
      remoteSession.fetch(`${origin}/api/cloud/chats?limit=100`, { cache: 'no-store' }),
    ])
    if (!projRes.ok || !chatRes.ok) return
    const projects = await projRes.json()
    const chats = await chatRes.json()
    if (!Array.isArray(projects) || !Array.isArray(chats)) return
    writeCloudCache({
      origin,
      synced_at_ms: Date.now(),
      projects: projects.slice(0, 100),
      chats: chats.slice(0, 100),
    })
  } catch {}
}

module.exports = { readCloudCache, syncFromRemoteSession }
