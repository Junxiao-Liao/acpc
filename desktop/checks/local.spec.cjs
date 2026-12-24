const { execFileSync } = require('node:child_process')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { test, expect, _electron } = require('@playwright/test')

test.setTimeout(90_000)

function alive(pid) {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

async function openLocalWindow(electronApp, launcher) {
  for (let attempt = 0; attempt < 20; attempt += 1) {
    const waiting = electronApp.waitForEvent('window', { timeout: 2_500 }).catch(() => null)
    await launcher.getByRole('button', { name: 'Open local workspace' }).click()
    const window = await waiting
    if (window !== null) return window
    const status = (await launcher.locator('#local-status').textContent()) ?? ''
    if (status !== '' && !status.includes('already open or opening')) {
      throw new Error('local mode failed to open: ' + status)
    }
  }
  throw new Error('local window did not open')
}

test('packaged desktop drives local sessions through the sidecar host', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-local-'))
  const workspace = path.join(root, 'workspace')
  const data = path.join(root, 'data')
  fs.mkdirSync(workspace)
  fs.mkdirSync(data)
  const binDir = path.resolve(__dirname, '..', '..', 'target', 'debug')
  const suffix = process.platform === 'win32' ? '.exe' : ''
  const acpcBin = path.join(binDir, `acpc${suffix}`)
  const fakeAcp = path.join(binDir, `fake_acp${suffix}`)
  const scenario = {
    version: 'v1',
    agent_name: 'sidecar-fixture',
    session_id: 'sidecar-session',
    capabilities: { load: true },
    pid_file: path.join(workspace, 'fixture-pid'),
    attach: {
      expect_session_id: 'sidecar-session',
      forbid_replay_from: true,
      steps: [{ type: 'finish' }],
    },
    prompts: [{ steps: [
      { type: 'text', text: 'fixture running' },
      { type: 'wait_cancel' },
      { type: 'finish', stop_reason: 'cancelled' },
    ] }],
  }
  execFileSync(acpcBin, [
    '--data-dir', data,
    'harness', 'add', 'fixture', fakeAcp,
    '--env', `ACPC_FAKE_SCENARIO=${JSON.stringify(scenario)}`,
    '--default',
  ])
  const executable = path.join(__dirname, '..', 'dist', 'acpc-linux-' + process.arch, 'acpc')
  let electronApp
  try {
    electronApp = await _electron.launch({ executablePath: executable, chromiumSandbox: true, args: [`--user-data-dir=${path.join(root, 'electron-data')}`] })
    const launcher = await electronApp.firstWindow()
    await electronApp.evaluate(({ dialog }, choices) => {
      const queue = [...choices]
      dialog.showOpenDialog = async (_owner, options) => {
        const next = queue.shift()
        if (!next) throw new Error('unexpected chooser')
        const properties = options.properties ?? []
        if (!properties.includes('openDirectory')) throw new Error('folder chooser is not a directory picker')
        return { canceled: false, filePaths: [next.value] }
      }
    }, [
      { key: 'data', value: data },
      { key: 'workspace', value: workspace },
    ])

    await launcher.getByRole('button', { name: 'Custom data folder (optional)' }).click()
    await expect(launcher.locator('#local-path-data-value')).toHaveText(data)
    await launcher.getByRole('button', { name: 'Workspace folder' }).click()
    await expect(launcher.locator('#local-path-workspace-value')).toHaveText(workspace)

    let local = await openLocalWindow(electronApp, launcher)
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await local.locator('#harness').selectOption('fixture')
    await local.locator('.topbar .desk-more summary').click()
    await expect(local.getByRole('button', { name: 'Harnesses' })).toBeVisible()
    await local.keyboard.press('Escape')
    await expect(local.getByLabel('Message')).toBeEnabled()
    await local.getByLabel('Message').fill('held prompt')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(local.locator('.transcript')).toContainText('fixture running', { timeout: 15_000 })
    await local.locator('.reading-pane .desk-more summary').click()
    await local.getByRole('button', { name: 'Details', exact: true }).click()
    await expect(local.getByLabel('Conversation details')).toBeVisible()
    await local.getByLabel('Conversation details').getByRole('button', { name: 'Close' }).click()
    await expect(local.getByLabel('Conversation details')).toHaveCount(0)

    const isolation = await local.evaluate(() => ({
      require: typeof window.require === 'undefined',
      process: typeof window.process === 'undefined',
      acpcLauncher: typeof window.acpcLauncher === 'undefined',
      keys: typeof window.acpcLocal === 'object' && window.acpcLocal !== null ? Object.keys(window.acpcLocal).sort() : null,
      functions: typeof window.acpcLocal === 'object' && window.acpcLocal !== null && Object.values(window.acpcLocal).every((value) => typeof value === 'function'),
    }))
    expect(isolation.require).toBe(true)
    expect(isolation.process).toBe(true)
    expect(isolation.acpcLauncher).toBe(true)
    expect(isolation.keys).toEqual([
      'attention',
      'bridgeConnect',
      'bridgeDisconnect',
      'bridgeStatus',
      'cancelTurn',
      'controls',
      'create',
      'decisions',
      'deleteHarness',
      'deleteProfile',
      'events',
      'form',
      'harnesses',
      'history',
      'notify',
      'pollLogin',
      'probeHarness',
      'profiles',
      'prompt',
      'registryCatalog',
      'release',
      'resolveForm',
      'resolvePermission',
      'resume',
      'saveHarness',
      'saveProfile',
      'saveSettings',
      'searchFiles',
      'searchModels',
      'sessions',
      'setEffort',
      'setMode',
      'setModel',
      'setTierPreferences',
      'settings',
      'skills',
      'startLogin',
      'subscribeSession',
      'switchHarness',
      'syncRegistry',
      'tierTargets',
    ])
    expect(isolation.functions).toBe(true)

    const pid = Number(fs.readFileSync(path.join(workspace, 'fixture-pid'), 'utf8').trim())
    expect(alive(pid)).toBe(true)
    await local.close()
    await expect.poll(() => alive(pid), { timeout: 20_000 }).toBe(false)
    await expect.poll(() => electronApp.evaluate(({ BrowserWindow }) => {
      const windows = BrowserWindow.getAllWindows()
      return windows.length === 1 && windows[0].isVisible()
    })).toBe(true)

    local = await openLocalWindow(electronApp, launcher)
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await local.getByRole('button', { name: /Saved session/ }).first().click()
    await expect(local.locator('.transcript')).toContainText('held prompt', { timeout: 15_000 })
    await expect(local.locator('.transcript')).toContainText('fixture running')
    await expect(local.getByLabel('Message')).toBeEnabled({ timeout: 10_000 })
    await local.getByLabel('Message').fill('second check')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(local.locator('.transcript')).toContainText('second check', { timeout: 15_000 })
  } finally {
    if (electronApp) await electronApp.close().catch(() => {})
    fs.rmSync(root, { recursive: true, force: true })
  }
})
