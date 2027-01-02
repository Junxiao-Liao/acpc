import fs from 'node:fs'
import path from 'node:path'

import { expect, test } from '@playwright/test'
import { withLocalApp } from './local_app'

function writeWorkspaceFile(workspace: string, relative: string) {
  const target = path.join(workspace, ...relative.split('/'))
  fs.mkdirSync(path.dirname(target), { recursive: true })
  fs.writeFileSync(target, 'completion fixture\n')
}

test('desktop composer slash commands and file completion use live harness controls and workspace search', async () => {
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
  const prepare = (workspace: string) => {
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
  }
  await withLocalApp(
    () => scenario,
    async ({ local }) => {
      const composer = local.getByLabel('Message')
      const transcript = local.getByRole('list', { name: 'Transcript' })
      await expect(composer).toBeEnabled()
      const typeComposer = async (text: string) => {
        await composer.fill('')
        await composer.pressSequentially(text)
      }
      await composer.fill('warm up')
      await local.getByRole('button', { name: 'Send' }).click()
      await expect(transcript).toContainText('echo: warm up')

      await typeComposer('/')
      const commands = local.getByRole('listbox')
      await expect(commands).toBeVisible()
      await expect(commands.getByRole('option', { name: /\/tiers/ })).toBeVisible()
      await expect(commands.getByText('fixture commands')).toBeVisible()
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
      await expect(transcript).toContainText('echo: /bridge')
      await expect(composer).toHaveValue('')

      await typeComposer('@cst')
      const files = local.getByRole('listbox')
      await expect(files.getByRole('option', { name: /core\/src\/alpha_story\.rs/ })).toBeVisible()
      await files.getByRole('option', { name: /core\/src\/alpha_story\.rs/ }).click()
      await expect(composer).toHaveValue('@core/src/alpha_story.rs ')
      await local.keyboard.type('please')
      await local.getByRole('button', { name: 'Send' }).click()
      await expect(transcript).toContainText('echo: @core/src/alpha_story.rs please')

      await typeComposer('@alpha')
      await expect(files.getByRole('option', { name: /alpha_rank/ })).toBeVisible()
      await expect(async () => {
        const optionText = await files.getByRole('option').allTextContents()
        const place = (name: string) => optionText.findIndex((text) => text.includes(name))
        const normal = place('core/src/alpha_rank.rs')
        expect(normal).toBeGreaterThanOrEqual(0)
        expect(place('target/generated/alpha_target.rs')).toBeGreaterThan(normal)
        expect(place('ignored/alpha_ignored.rs')).toBeGreaterThan(normal)
      }).toPass()

      const chosen = files.getByRole('option', { selected: true })
      await expect(async () => {
        if (!(await chosen.innerText()).includes('alpha_target.rs'))
          await local.keyboard.press('ArrowDown')
        await expect(chosen).toContainText('alpha_target.rs', { timeout: 250 })
      }).toPass({ intervals: [0] })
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
    },
    { prepare },
  )
})
