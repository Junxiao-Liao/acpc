import { expect, type Page } from '@playwright/test'

export const ECHO = {
  version: 'v1',
  agent_name: 'echo-fixture',
  session_id: 'echo-session',
  capabilities: { load: true },
  prompts: [{ steps: [{ type: 'text', text: 'echo: {{prompt_text}}' }, { type: 'finish' }] }],
  repeat_last_prompt: true,
}

export const transcript = (page: Page) => page.getByRole('list', { name: 'Transcript' })

export async function startSession(local: Page) {
  await local.getByLabel('Message').fill('warm up')
  await local.getByRole('button', { name: 'Send' }).click()
  await expect(transcript(local)).toContainText('echo: warm up', { timeout: 15_000 })
}
