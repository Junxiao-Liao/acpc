import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { SECRET_ID, WORK_IDS } from '../../gallery/samples/catalog'
import { runningConversation } from '../../gallery/samples/conversations'
import { SESSION_IDS, SESSIONS } from '../../gallery/samples/desktop'
import { replyTo, sendByEnter } from '../../support/actions'
import { test } from '../../support/test'

const SENT = 'Is that also true for old files?'
const NEXT = 'And add a check.'

const message = (page: Page) => page.getByLabel('Message', { exact: true })
const excerpts = (page: Page) => page.getByRole('list', { name: 'Selected text' })

type HeldWindow = {
  acpcLocal: Record<string, unknown>
  prompts: string[]
  finishPrompt: (reply: unknown) => void
}

async function openRemote(page: Page) {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.changed}`)
  const prompts: string[] = []
  let finish = (_accepted: boolean) => {}
  await page.route('**/prompts', async (route) => {
    prompts.push(route.request().postDataJSON().text)
    const accepted = await new Promise<boolean>((resolve) => {
      finish = resolve
    })
    await route.fulfill(
      accepted ? { json: { status: 'accepted' } } : { status: 413, json: { error: 'too large' } },
    )
  })
  return {
    sent: async () => prompts,
    finish: async (accepted: boolean) => finish(accepted),
  }
}

async function holdPrompts(page: Page) {
  await page.evaluate(() => {
    const held = window as unknown as HeldWindow
    held.prompts = []
    held.acpcLocal.prompt = (_id: string, text: string) => {
      held.prompts.push(text)
      return new Promise((resolve) => {
        held.finishPrompt = resolve
      })
    }
  })
  return {
    sent: () => page.evaluate(() => (window as unknown as HeldWindow).prompts),
    finish: (accepted: boolean) =>
      page.evaluate(
        (reply) => (window as unknown as HeldWindow).finishPrompt(reply),
        accepted
          ? { status: 202, data: { turn_id: 'one' } }
          : { status: 409, data: null, error: 'The harness is busy' },
      ),
  }
}

async function openDesktop(page: Page) {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  await expect(message(page)).toBeVisible()
  return holdPrompts(page)
}

const STOPS = 'Sending stops the answer'
const ADDS = 'Add to the running answer'

const SITUATIONS = [
  { name: 'an answer that cannot take it runs', session: 'running', told: STOPS },
  { name: 'an approval of such an answer waits', session: 'approval', told: STOPS },
  { name: 'an answer that can take it runs', session: 'workers', told: ADDS },
  { name: 'a question of such an answer waits', session: 'question', told: ADDS },
] as const

for (const { name, session, told } of SITUATIONS)
  test(`the message box says what sending does while ${name}`, async ({ page }) => {
    await openHostedPage(page, {}, `/#/session/${WORK_IDS[session]}`)
    await expect(message(page)).toHaveAttribute('placeholder', told)
    await openDesktopPage(page, {}, `#/session/${SESSION_IDS[session]}`)
    await expect(message(page)).toHaveAttribute('placeholder', told)
  })

test('the message box says that a temporary answer is stopped, and no longer once it stops', async ({
  page,
}) => {
  await openHostedPage(
    page,
    { secret: runningConversation(SECRET_ID) },
    `/#/temporary/${SECRET_ID}`,
  )
  await expect(message(page)).toHaveAttribute('placeholder', STOPS)
  await page.route('**/cancel', () => {})
  await page.getByRole('button', { name: 'Stop', exact: true }).click()
  await expect(message(page)).toHaveAttribute('placeholder', 'Reply')
})

const VIEWS = [
  { name: 'the remote view', open: openRemote },
  { name: 'the desktop app', open: openDesktop },
]

for (const { name, open } of VIEWS) {
  test(`what is typed after Enter in ${name} is the next message`, async ({ page }) => {
    const host = await open(page)
    await message(page).fill(SENT)
    await sendByEnter(message(page))
    await expect(message(page)).toHaveValue('')
    await page.keyboard.type(NEXT)
    await expect.poll(host.sent).toEqual([SENT])
    await host.finish(true)
    await expect(page.getByRole('button', { name: 'Send', exact: true })).toBeEnabled()
    await expect(message(page)).toHaveValue(NEXT)
    await sendByEnter(message(page))
    await expect.poll(host.sent).toEqual([SENT, NEXT])
  })

  test(`a message that ${name} could not send comes back in front of the next one`, async ({
    page,
  }) => {
    const host = await open(page)
    await replyTo(page, page.getByRole('list', { name: 'Transcript' }), 'trims once')
    await page.keyboard.type(SENT)
    await sendByEnter(message(page))
    await expect(message(page)).toHaveValue('')
    await expect(excerpts(page)).toHaveCount(0)
    await page.keyboard.type(NEXT)
    await expect.poll(host.sent).toEqual([`> trims once\n\n${SENT}`])
    await host.finish(false)
    await expect(excerpts(page).getByRole('listitem')).toHaveCount(1)
    await expect(message(page)).toHaveValue(`${SENT}\n\n${NEXT}`)
  })

  test(`a reload of ${name} during sending keeps the message and the next one`, async ({
    page,
  }) => {
    const host = await open(page)
    await message(page).fill(SENT)
    await sendByEnter(message(page))
    await expect.poll(host.sent).toEqual([SENT])
    await page.keyboard.type(NEXT)
    await expect(message(page)).toHaveValue(NEXT)
    await page.reload()
    await expect(message(page)).toHaveValue(`${SENT}\n\n${NEXT}`)
  })
}

test('what is typed while a harness starts is the next message of its session', async ({
  page,
}) => {
  const id = '99999999-9999-4999-8999-999999999999'
  await openDesktopPage(page)
  await page.evaluate(
    ({ created, sessions }) => {
      const { acpcLocal } = window as unknown as HeldWindow
      acpcLocal.create = () => {
        acpcLocal.sessions = () => Promise.resolve({ status: 200, data: [created, ...sessions] })
        return Promise.resolve({ status: 201, data: { id: created.id } })
      }
    },
    { created: { ...SESSIONS[0], id, title: undefined, active: true }, sessions: SESSIONS },
  )
  const host = await holdPrompts(page)
  await message(page).fill(SENT)
  await sendByEnter(message(page))
  await expect(message(page)).toHaveValue('')
  await expect(page.getByRole('main').getByText(SENT)).toBeVisible()
  await page.keyboard.type(NEXT)
  await expect.poll(host.sent).toEqual([SENT])
  await host.finish(true)
  await expect(page.getByRole('heading', { level: 1, name: SENT })).toBeVisible()
  await expect(message(page)).toHaveValue(NEXT)
})
