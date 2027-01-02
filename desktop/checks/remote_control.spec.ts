import fs from 'node:fs'
import path from 'node:path'

import { expect, type Page, test } from '@playwright/test'
import { nextWindow } from './desktop_helpers'
import { ECHO, startSession, transcript } from './echo_session'
import { type LocalApp, withLocalApp } from './local_app'
import {
  MESSAGE_BYTES,
  NAME,
  openRemoteControlServer,
  PASSWORD,
  TOKEN,
} from './remote_control_fixture'

const CONTINUED = {
  ...ECHO,
  attach: {
    expect_session_id: ECHO.session_id,
    forbid_replay_from: true,
    steps: [{ type: 'finish' }],
  },
}

async function withSharingServer(
  use: (
    server: Awaited<ReturnType<typeof openRemoteControlServer>>,
    opened: LocalApp,
  ) => Promise<void>,
  scenario: unknown = ECHO,
) {
  const server = await openRemoteControlServer()
  try {
    await withLocalApp(
      () => scenario,
      (opened) => use(server, opened),
      {
        env: { NODE_EXTRA_CA_CERTS: server.certPath },
      },
    )
  } finally {
    await server.close()
  }
}

async function share(local: Page, address: string): Promise<void> {
  await local.getByRole('button', { name: 'Remote control', exact: true }).click()
  const dialog = local.getByRole('dialog', { name: 'Remote control' })
  await dialog.getByLabel('Web address').fill(address)
  await dialog.getByRole('button', { name: 'Use an access token' }).click()
  await dialog.getByLabel('Access token').fill(TOKEN)
  await dialog.getByRole('button', { name: 'Connect' }).click()
  await expect(local.getByRole('button', { name: 'Remote control on' })).toBeVisible()
}

type LocalHistory = {
  acpcLocal: {
    history: (id: string) => Promise<{ data: { events: Array<{ kind: string; seq: number }> } }>
  }
}

const lastFinished = (local: Page, id: string) =>
  local.evaluate(async (session) => {
    const { data } = await (window as unknown as LocalHistory).acpcLocal.history(session)
    const last = data.events.at(-1)
    return last?.kind === 'prompt_finished' ? last.seq : 0
  }, id)

test('a slow connection gets a long session without starting again', async () => {
  const repeated = Array.from({ length: 450 }, () => '{{prompt_text}}')
  const long = [{ type: 'chunks', pieces: repeated }, { type: 'finish' }]
  const scenario = { ...ECHO, prompts: [...ECHO.prompts, { steps: long }] }
  await withSharingServer(async (server, { local }) => {
    await startSession(local)
    await share(local, server.address)
    const id = local.url().split('/').at(-1) ?? ''
    await local.getByRole('link', { name: 'New session' }).click()
    await expect.poll(() => lastFinished(local, id)).toBeGreaterThan(0)
    const warmUp = await lastFinished(local, id)
    server.stopReading()
    server.send({ type: 'submit_prompt', request_id: 'long', text: 'x'.repeat(50_000) })
    await expect.poll(() => lastFinished(local, id)).toBeGreaterThan(warmUp)
    server.readOn()
    const finished = () =>
      server
        .received('event')
        .filter(({ event }) => (event as { kind?: string }).kind === 'prompt_finished').length
    await expect.poll(finished).toBe(2)
    expect(server.received('register')).toHaveLength(1)
  }, scenario)
})

test('a shared session is shared again when it continues, until it is stopped', async () => {
  await withSharingServer(async (server, { app, launcher, local }) => {
    await startSession(local)
    const { hash } = new URL(local.url())
    await share(local, server.address)
    const closeAndContinue = async (page: Page) => {
      await page.close()
      const opened = nextWindow(app)
      await launcher.getByRole('button', { name: 'workspace', exact: true }).click()
      const again = await opened
      await again.waitForLoadState('domcontentloaded')
      await again.locator(`a[href="${hash}"]`).first().click()
      await again.getByLabel('Message').fill('go on')
      await again.getByRole('button', { name: 'Send' }).click()
      await expect(transcript(again)).toContainText('echo: go on')
      return again
    }
    const second = await closeAndContinue(local)
    const on = second.getByRole('button', { name: 'Remote control on' })
    await expect(on).toBeVisible()
    expect(server.received('register')).toHaveLength(2)
    await on.click()
    await second.getByRole('button', { name: 'Stop remote control' }).click()

    const third = await closeAndContinue(second)
    const stopped = third.getByRole('button', { name: 'Remote control', exact: true })
    await expect(stopped).toBeVisible()
    expect(server.received('register')).toHaveLength(2)
    await stopped.click()
    await expect(third.getByRole('button', { name: 'Remote control on' })).toBeVisible()
    expect(server.received('register')).toHaveLength(3)
  }, CONTINUED)
})

test('a local session is shared, steered from the server and stopped again', async () => {
  await withSharingServer(async (server, { local, root }) => {
    await startSession(local)
    const open = local.getByRole('button', { name: 'Remote control', exact: true })
    await open.click()
    const dialog = local.getByRole('dialog', { name: 'Remote control' })
    await dialog.getByLabel('Web address').fill(server.address)
    await dialog.getByLabel('Name').fill(NAME)
    await dialog.getByLabel('Password', { exact: true }).fill('a wrong password')
    await dialog.getByRole('button', { name: 'Sign in' }).click()
    await expect(dialog.getByText('The name or the password is wrong.')).toBeVisible()
    await dialog.getByLabel('Password', { exact: true }).fill(PASSWORD)
    await dialog.getByRole('button', { name: 'Sign in' }).click()
    await expect(dialog).toHaveCount(0)
    const on = local.getByRole('button', { name: 'Remote control on' })
    await expect(on).toBeVisible()

    expect(server.signIns.map(({ path: address, password }) => [address, password])).toEqual([
      ['/api/auth/sign-in', 'a wrong password'],
      ['/api/auth/sign-in', PASSWORD],
    ])
    expect(server.signIns.at(-1)?.client).toBe('native')

    const [registered] = server.received('register')
    expect(registered.title).toBe('')
    expect(String(registered.computer)).not.toBe('')
    expect(registered.capabilities).toEqual(expect.arrayContaining(['deep_research', 'swarm']))
    await expect.poll(() => JSON.stringify(server.received('event'))).toContain('echo: warm up')

    server.send({ type: 'submit_prompt', request_id: 'request-1', text: 'from the phone' })
    await expect(transcript(local)).toContainText('echo: from the phone')
    await expect
      .poll(() => server.received('response').at(0))
      .toMatchObject({ request_id: 'request-1', ok: true })

    server.send({
      type: 'submit_prompt',
      request_id: 'request-2',
      text: 'a long log '.repeat(MESSAGE_BYTES / 8),
    })
    await expect
      .poll(() => JSON.stringify(server.received('event')))
      .toContain('The rest is only on the computer that runs this session.')
    for (const event of server.received('event'))
      expect(JSON.stringify(event).length).toBeLessThanOrEqual(MESSAGE_BYTES)
    server.send({ type: 'submit_prompt', request_id: 'request-3', text: ' ' })
    await expect
      .poll(() => server.received('response').at(-1))
      .toMatchObject({
        request_id: 'request-3',
        ok: false,
        payload: { error: 'prompt not accepted: the message is empty' },
      })
    server.send({ type: 'paint_the_wall', request_id: 'request-4' })
    await expect
      .poll(() => server.received('response').at(-1))
      .toMatchObject({
        request_id: 'request-4',
        ok: false,
        payload: { error: 'this acpc does not know the command; update it' },
      })
    server.send({ type: 'list_boards', request_id: 'request-5' })
    await expect
      .poll(() => server.received('response').at(-1))
      .toMatchObject({ request_id: 'request-5', ok: true, payload: [] })
    const post = { board: 'swarm', text: 'Hello', to: ['alpha'] }
    for (const [request_id, command, error] of [
      ['request-6', { type: 'read_board', board: 'swarm', after: 0 }, 'unknown board'],
      ['request-7', { type: 'post_to_board', ...post }, 'post not accepted'],
    ] as const) {
      server.send({ request_id, ...command })
      await expect
        .poll(() => server.received('response').at(-1))
        .toMatchObject({
          request_id,
          ok: false,
          payload: { error: expect.stringContaining(error) },
        })
    }

    server.drop()
    await expect.poll(() => server.received('register').length).toBe(2)
    await expect(on).toBeVisible()
    await on.click()
    await local.getByRole('button', { name: 'Stop remote control' }).click()
    await expect(open).toBeVisible()

    server.refuseNextSession('work identifier unavailable')
    await open.click()
    await expect(dialog.getByText('work identifier unavailable')).toBeVisible()
    await local.keyboard.press('Escape')
    await open.click()
    await expect(on).toBeVisible()
    await expect(dialog).toHaveCount(0)
    const stored = path.join(root, 'electron-data', 'remote-control.json')
    expect(fs.readFileSync(stored, 'utf8')).not.toContain(TOKEN)

    const stopped = local.getByRole('button', { name: 'Remote control stopped' })
    const registrations = server.received('register').length
    server.send({ type: 'close' })
    await expect(stopped).toBeVisible()
    await stopped.click()
    await expect(on).toBeVisible()
    expect(server.received('register')).toHaveLength(registrations + 1)

    server.refuseFromNow()
    await stopped.click()
    await expect(dialog.getByText('The server does not accept this sign-in.')).toBeVisible()
    await expect(dialog.getByLabel('Web address')).toHaveValue(server.address)
    await expect(dialog.getByLabel('Name')).toHaveValue(NAME)
    await dialog.getByRole('button', { name: 'Use an access token' }).click()
    await dialog.getByLabel('Access token').fill('a-wrong-access-token')
    await dialog.getByRole('button', { name: 'Connect' }).click()
    await expect(dialog.getByText('The server does not accept this sign-in.')).toBeVisible()
  })
})
