import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { agentUpdate, asked, eventLog, finished } from '../../gallery/samples/eventLog'
import { replyTo, selectText, sendByEnter } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const TURNS = 60
const TURNS_ON_A_PAGE = 12
const EVENTS_OF_A_TURN = 3
const EVENTS_ON_A_PAGE = TURNS_ON_A_PAGE * EVENTS_OF_A_TURN

type PagedWindow = {
  acpcLocal: Record<string, unknown>
  askedBefore: number[]
  refusesPages: boolean
}

const transcript = (page: Page) => page.getByRole('list', { name: 'Transcript' })
const message = (page: Page) => page.getByLabel('Message', { exact: true })
const excerpts = (page: Page) => page.getByRole('list', { name: 'Selected text' })
const reply = (page: Page) => page.getByRole('button', { name: 'Reply', exact: true })
const earlier = (page: Page) => page.getByRole('button', { name: 'Earlier messages' })
const passage = (turn: number) => `Passage ${turn} of the answer.`

const sampleTurn = (turn: number) => [
  asked(`turn-${turn}`, `Question ${turn}?`),
  agentUpdate({
    sessionUpdate: 'agent_message',
    messageId: `answer-${turn}`,
    content: [
      { type: 'text', text: `${passage(turn)}\n\n${'More words for this answer. '.repeat(20)}` },
    ],
  }),
  finished(`turn-${turn}`),
]

async function openLongConversation(page: Page) {
  const id = SESSION_IDS.repair
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', { status: 'accepted' })
  await page.evaluate(
    ([events, size]) => {
      const paged = window as unknown as PagedWindow
      paged.askedBefore = []
      paged.refusesPages = false
      paged.acpcLocal.history = (session: string, before?: number) => {
        if (before !== undefined) paged.askedBefore.push(before)
        if (paged.refusesPages) return Promise.resolve({ status: 503, data: null })
        const head = before === undefined ? events.length : before - 1
        const floor = Math.max(head - size + 1, 1)
        return Promise.resolve({
          status: 200,
          data: {
            version: 1,
            logical_session_id: session,
            head,
            floor,
            before: before ?? null,
            state: [],
            events: events.slice(floor - 1, head),
          },
        })
      }
    },
    [
      eventLog(id, Array.from({ length: TURNS }, (_, turn) => sampleTurn(turn)).flat()),
      EVENTS_ON_A_PAGE,
    ] as const,
  )
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(transcript(page).getByText(passage(TURNS - 1))).toBeInViewport()
  return host
}

const olderPagesAsked = (page: Page) =>
  page.evaluate(() => (window as unknown as PagedWindow).askedBefore)

const topOf = async (page: Page, turn: number) =>
  Math.round((await transcript(page).getByText(passage(turn)).boundingBox())?.y ?? Number.NaN)

async function scrollUpTo(page: Page, turn: number) {
  const wanted = transcript(page).getByText(passage(turn))
  const isBelow = async () => (await wanted.count()) > 0 && (await topOf(page, turn)) > 0
  await transcript(page).hover()
  await expect(async () => {
    await page.mouse.wheel(0, (await isBelow()) ? 300 : -700)
    await expect(wanted).toBeInViewport({ timeout: 250 })
  }).toPass({ intervals: [30] })
}

test('scrolling up reads earlier messages without a click', async ({ page }) => {
  await openLongConversation(page)
  expect(await olderPagesAsked(page)).toEqual([])
  await scrollUpTo(page, 0)
  await expect(earlier(page)).toHaveCount(0)
  expect(await olderPagesAsked(page)).toEqual([145, 109, 73, 37])
  await expect(transcript(page).getByText(/^Question \d+\?$/)).toHaveCount(TURNS)
})

test('passages of older and newer messages are answered in one message', async ({ page }) => {
  const host = await openLongConversation(page)
  await replyTo(page, transcript(page), passage(TURNS - 1))
  await page.keyboard.type('Is this new?')
  await scrollUpTo(page, 20)
  await replyTo(page, transcript(page), passage(20))
  await expect(transcript(page).getByText(passage(20))).toBeInViewport()
  await page.keyboard.type('And this?')
  await scrollUpTo(page, 3)
  await replyTo(page, transcript(page), passage(3))
  await expect(excerpts(page).getByRole('listitem')).toHaveCount(3)
  await page.keyboard.type('That was the start.')
  await sendByEnter(message(page))
  await expect
    .poll(async () => (await host.callsOf('prompt')).map((call) => call[1]))
    .toEqual([
      [
        `> ${passage(TURNS - 1)}\n\nIs this new?`,
        `> ${passage(20)}\n\nAnd this?`,
        `> ${passage(3)}\n\nThat was the start.`,
      ].join('\n\n'),
    ])
})

test('the text and its button stay in place when earlier messages arrive', async ({ page }) => {
  await openLongConversation(page)
  const oldest = TURNS - TURNS_ON_A_PAGE
  await page.evaluate(() => {
    const paged = window as unknown as PagedWindow
    const history = paged.acpcLocal.history as (...values: unknown[]) => Promise<unknown>
    paged.acpcLocal.history = async (...values: unknown[]) => {
      await new Promise((resolve) => {
        window.addEventListener('answer-now', resolve, { once: true })
      })
      return history(...values)
    }
  })
  await selectText(transcript(page), passage(oldest))
  await expect(reply(page)).toBeVisible()
  await expect(earlier(page)).toBeDisabled()
  const text = await topOf(page, oldest)
  const button = await reply(page).boundingBox()
  await page.evaluate(() => window.dispatchEvent(new Event('answer-now')))
  await expect(transcript(page).getByText(passage(oldest - 1))).toBeAttached()
  await expect.poll(() => topOf(page, oldest)).toBe(text)
  await expect
    .poll(async () => Math.round((await reply(page).boundingBox())?.y ?? 0))
    .toBe(Math.round(button?.y ?? -1))
  await reply(page).click()
  await expect(excerpts(page).getByRole('listitem')).toHaveText(passage(oldest))
})

test('earlier messages that cannot be read are asked for once, then on a click', async ({
  page,
}) => {
  await openLongConversation(page)
  await page.evaluate(() => {
    const paged = window as unknown as PagedWindow
    paged.refusesPages = true
  })
  await scrollUpTo(page, TURNS - TURNS_ON_A_PAGE)
  await page.mouse.wheel(0, -2000)
  await expect(earlier(page)).toBeInViewport()
  await expect(earlier(page)).toBeEnabled()
  await page.mouse.wheel(0, 300)
  await page.mouse.wheel(0, -2000)
  await expect(earlier(page)).toBeInViewport()
  expect(await olderPagesAsked(page)).toEqual([145])
  await page.evaluate(() => {
    const paged = window as unknown as PagedWindow
    paged.refusesPages = false
  })
  await earlier(page).click()
  await expect(transcript(page).getByText(passage(TURNS - TURNS_ON_A_PAGE - 1))).toBeAttached()
  expect((await olderPagesAsked(page)).filter((before) => before === 145)).toHaveLength(2)
})

test('a held mouse selects on into earlier messages and ends inside the conversation', async ({
  page,
}) => {
  await openLongConversation(page)
  const from = await transcript(page)
    .getByText(passage(TURNS - 1))
    .boundingBox()
  if (from === null) throw new Error('the last answer is not shown')
  await page.mouse.move(from.x + 60, from.y + from.height / 2)
  await page.mouse.down()
  await page.mouse.move(from.x + 40, 60, { steps: 5 })
  await page.mouse.move(from.x + 20, 10, { steps: 5 })
  await expect.poll(async () => (await olderPagesAsked(page)).length).toBeGreaterThan(0)
  await expect(transcript(page).getByText(passage(TURNS - TURNS_ON_A_PAGE - 1))).toBeAttached()
  await page.mouse.up()
  await page.mouse.wheel(0, 300)
  await transcript(page).hover()
  await reply(page).click()
  const excerpt = await excerpts(page).getByRole('listitem').innerText()
  expect(excerpt).not.toContain('Find out why')
  await expect(message(page)).toBeFocused()
})
