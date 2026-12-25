import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { _electron, expect, test } from '@playwright/test'
import type { ElectronApp } from './desktop_helpers'
import {
  debugBinary,
  mockDirectoryChooser,
  openLocalWindow,
  packagedExecutable,
} from './desktop_helpers'

test.setTimeout(90_000)

function writeWorkspaceFile(workspace: string, relative: string) {
  const target = path.join(workspace, ...relative.split('/'))
  fs.mkdirSync(path.dirname(target), { recursive: true })
  fs.writeFileSync(target, 'completion fixture\n')
}

test('desktop composer slash commands and file completion use live harness controls and workspace search', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-composer-'))
  const workspace = path.join(root, 'workspace')
  const data = path.join(root, 'data')
  fs.mkdirSync(workspace)
  fs.mkdirSync(data)
  for (const relative of [
    'core/src/alpha_story.rs',
    'core/src/alpha_rank.rs',
    'target/generated/alpha_target.rs',
    'ignored/alpha_ignored.rs',
    'deeply/nested/directories/for/file/completion/with/a/very/descriptive/long_file_name_target.rs',
  ]) {
    writeWorkspaceFile(workspace, relative)
  }
  fs.writeFileSync(path.join(workspace, '.gitignore'), 'ignored/\n')
  const acpcBin = debugBinary('acpc')
  const fakeAcp = debugBinary('fake_acp')
  const scenario = {
    version: 'v1',
    agent_name: 'composer-fixture',
    session_id: 'composer-session',
    capabilities: { load: true },
    controls: {
      available_commands: [
        {
          name: 'models',
          description: 'Search the harness model catalog',
          input: { hint: '<query>' },
        },
        { name: 'bridge', description: 'Harness-native bridge' },
      ],
    },
    prompts: [
      {
        steps: [{ type: 'text', text: 'echo: {{prompt_text}}' }, { type: 'finish' }],
      },
    ],
    repeat_last_prompt: true,
  }
  execFileSync(acpcBin, [
    '--data-dir',
    data,
    'harness',
    'add',
    'fixture',
    fakeAcp,
    '--env',
    `ACPC_FAKE_SCENARIO=${JSON.stringify(scenario)}`,
    '--default',
  ])
  const executable = packagedExecutable()
  let electronApp: ElectronApp | undefined
  try {
    electronApp = await _electron.launch({
      executablePath: executable,
      chromiumSandbox: true,
      args: [`--user-data-dir=${path.join(root, 'electron-data')}`],
    })
    const launcher = await electronApp.firstWindow()
    await mockDirectoryChooser(electronApp, [
      { key: 'data', value: data },
      { key: 'workspace', value: workspace },
    ])

    await launcher.getByRole('button', { name: 'Custom data folder (optional)' }).click()
    await expect(launcher.locator('#local-path-data-value')).toHaveText(data)
    await launcher.getByRole('button', { name: 'Workspace folder' }).click()
    await expect(launcher.locator('#local-path-workspace-value')).toHaveText(workspace)
    const local = await openLocalWindow(electronApp, launcher)
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await expect(local.getByRole('button', { name: /^Model: fixture/ })).toBeVisible()
    const composer = local.getByLabel('Message')
    const transcript = local.getByRole('list', { name: 'Transcript' })
    await expect(composer).toBeEnabled()
    const typeComposer = async (text: string) => {
      await composer.fill('')
      await composer.pressSequentially(text)
    }
    await composer.fill('warm up')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(transcript).toContainText('echo: warm up', { timeout: 15_000 })

    await typeComposer('/')
    const commands = local.getByRole('listbox')
    await expect(commands).toBeVisible()
    await expect(commands.getByRole('option', { name: /\/tiers/ })).toBeVisible()
    await expect(commands.getByRole('option', { name: /\/models/ })).toContainText('fixture')
    await expect(commands.getByRole('option', { name: /\/models/ })).toContainText('<query>')
    await expect(commands.getByRole('option', { name: /\/models/ })).toContainText(
      'Search the harness model catalog',
    )
    await expect(commands).not.toContainText('(alias')
    await expect(commands).not.toContainText('…')
    await typeComposer('/mod')
    await expect(commands.getByRole('option', { name: /\/tiers/ })).toBeVisible()
    await expect(commands.getByRole('option', { name: /\/models/ })).toBeVisible()
    await typeComposer('/bridge')
    await commands.getByRole('option', { name: /\/fixture:bridge/ }).click()
    await expect(transcript).toContainText('echo: /bridge', { timeout: 15_000 })
    await expect(composer).toHaveValue('')

    await typeComposer('@cst')
    const files = local.getByRole('listbox')
    await expect(files.getByRole('option', { name: /core\/src\/alpha_story\.rs/ })).toBeVisible()
    await files.getByRole('option', { name: /core\/src\/alpha_story\.rs/ }).click()
    await expect(composer).toHaveValue('@core/src/alpha_story.rs ')
    await local.keyboard.type('please')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(transcript).toContainText('echo: @core/src/alpha_story.rs please', {
      timeout: 15_000,
    })

    await typeComposer('@alpha')
    await expect(files.getByRole('option', { name: /alpha_rank/ })).toBeVisible()
    const optionText = await files.getByRole('option').allTextContents()
    const normal = optionText.findIndex((text) => text.includes('core/src/alpha_rank.rs'))
    const target = optionText.findIndex((text) => text.includes('target/generated/alpha_target.rs'))
    const ignored = optionText.findIndex((text) => text.includes('ignored/alpha_ignored.rs'))
    expect(normal).toBeGreaterThanOrEqual(0)
    expect(target).toBeGreaterThan(normal)
    expect(ignored).toBeGreaterThan(normal)

    for (let row = 0; row < target; row += 1) await local.keyboard.press('ArrowDown')
    await local.keyboard.press('Enter')
    await expect(composer).toHaveValue('@target/generated/alpha_target.rs ')
    await typeComposer('@alpha')
    await files.getByRole('option', { name: /core\/src\/alpha_rank\.rs/ }).click()
    await expect(composer).toHaveValue('@core/src/alpha_rank.rs ')

    await typeComposer('@long')
    const longPath =
      'deeply/nested/directories/for/file/completion/with/a/very/descriptive/long_file_name_target.rs'
    await expect(files.getByRole('option', { name: new RegExp(longPath) })).toBeVisible()
    await expect(files).not.toContainText('…')
    await local.keyboard.press('Escape')
    await expect(files).toBeHidden()
    await expect(composer).toHaveValue('@long')

    await typeComposer('@cst')
    await expect(files.getByRole('option', { name: /core\/src\/alpha_story\.rs/ })).toBeVisible()
    await local.keyboard.press('Tab')
    await expect(composer).toHaveValue('@core/src/alpha_story.rs ')
  } finally {
    if (electronApp !== undefined) await electronApp.close().catch(() => {})
    fs.rmSync(root, { recursive: true, force: true })
  }
})
