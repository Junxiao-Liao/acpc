import fs from 'node:fs'
import path from 'node:path'

import { expect, test } from '@playwright/test'
import { ECHO, startSession, transcript } from './echo_session'
import { type LocalApp, withLocalApp } from './local_app'
import {
  CODE,
  EMAIL,
  MESSAGE_BYTES,
  openRemoteControlServer,
  TOKEN,
} from './remote_control_fixture'

test.setTimeout(120_000)

async function withSharingServer(
  use: (
    server: Awaited<ReturnType<typeof openRemoteControlServer>>,
    opened: LocalApp,
  ) => Promise<void>,
) {
  const server = await openRemoteControlServer()
  try {
    await withLocalApp(
      () => ECHO,
      (opened) => use(server, opened),
      {
        env: { NODE_EXTRA_CA_CERTS: server.certPath },
      },
    )
  } finally {
    await server.close()
  }
}

test('a local session is shared, steered from the server and stopped again', async () => {
  await withSharingServer(async (server, { local, root }) => {
    await startSession(local)
    const open = local.getByRole('button', { name: 'Remote control', exact: true })
    await open.click()
    const dialog = local.getByRole('dialog', { name: 'Remote control' })
    await dialog.getByLabel('Server address').fill(server.address)
    await dialog.getByLabel('Email address').fill(EMAIL)
    await dialog.getByRole('button', { name: 'Send code' }).click()
    await dialog.getByLabel('Verification code').fill('111111')
    await expect(dialog.getByText('This code is wrong or has expired.')).toBeVisible()
    await dialog.getByLabel('Verification code').fill(CODE)
    await expect(dialog).toHaveCount(0)
    const on = local.getByRole('button', { name: 'Remote control on' })
    await expect(on).toBeVisible()

    expect(server.signIns.map(({ path: address, code }) => [address, code])).toEqual([
      ['/api/auth/otp/request', undefined],
      ['/api/auth/otp/verify', '111111'],
      ['/api/auth/otp/verify', CODE],
    ])
    expect(server.signIns.at(-1)?.client).toBe('native')

    const [registered] = server.received('register')
    expect(registered.title).toBe('')
    expect(String(registered.computer)).not.toBe('')
    expect(registered.capabilities).toContain('deep_research')
    await expect.poll(() => JSON.stringify(server.received('event'))).toContain('echo: warm up')

    server.send({ type: 'submit_prompt', request_id: 'request-1', text: 'from the phone' })
    await expect(transcript(local)).toContainText('echo: from the phone', { timeout: 15_000 })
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
        payload: { error: 'prompt not accepted: queued prompt must not be whitespace' },
      })
    server.send({ type: 'paint_the_wall', request_id: 'request-4' })
    await expect
      .poll(() => server.received('response').at(-1))
      .toMatchObject({
        request_id: 'request-4',
        ok: false,
        payload: { error: 'this acpc does not know the command; update it' },
      })

    server.drop()
    await expect.poll(() => server.received('register').length, { timeout: 15_000 }).toBe(2)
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
    await expect(dialog.getByLabel('Server address')).toHaveValue(server.address)
    await expect(dialog.getByLabel('Email address')).toHaveValue(EMAIL)
    await dialog.getByRole('button', { name: 'Use an access token' }).click()
    await dialog.getByLabel('Access token').fill('a-wrong-access-token')
    await dialog.getByRole('button', { name: 'Connect' }).click()
    await expect(dialog.getByText('The server does not accept this sign-in.')).toBeVisible()
  })
})
