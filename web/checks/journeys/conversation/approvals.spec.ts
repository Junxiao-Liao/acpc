import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { runningConversation } from '../../gallery/samples/conversations'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import {
  askedArguments,
  askedChange,
  askedCommand,
  eventLog,
  explained,
  permissionRequested,
  permissionWithdrawn,
  type SampleStep,
} from '../../gallery/samples/eventLog'
import { watchLocalHost } from '../../support/localHost'
import { expectNoSidewaysScroll } from '../../support/pageChecks'
import { test } from '../../support/test'

const DECISION = 'dddddddd-0000-4000-8000-000000000001'

const waiting = (page: Page) => page.getByRole('region', { name: 'Waiting for your answer' })

async function askedFor(page: Page, title: string, more: Record<string, unknown> = {}) {
  const id = SESSION_IDS.running
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await page.evaluate((shown) => {
    location.hash = `#/session/${shown}`
  }, id)
  await expect(page.getByLabel('Message', { exact: true })).toBeVisible()
  const known = runningConversation(id).length
  const send = (steps: SampleStep[], after = 0) =>
    host.send(eventLog(id, steps).map((event) => ({ ...event, seq: event.seq + known + after })))
  const requested = permissionRequested(DECISION, title, more)
  await host.replyWith('decisions', [{ type: 'permission', card: requested.card }])
  await send([requested])
  await expect(waiting(page)).toBeVisible()
  return send
}

const REQUESTS = [
  {
    what: 'a command says where it runs and what it is for',
    title: 'Publish',
    content: [
      askedCommand('make publish --all', '/srv/other'),
      askedArguments('env: {"MODE":"fast"}'),
      explained('Uploads the new version'),
    ],
    applies: 'make publish …',
    heading: 'Run a command?',
    shown: [
      'Publish · Uploads the new version',
      'make publish --all',
      'in /srv/other',
      'env: {"MODE":"fast"}',
      'Always allow make publish … in this session',
    ],
  },
  {
    what: 'a command that was cut says how much is missing',
    title: 'cat <<EOF > notes.txt…',
    content: [
      {
        type: 'command',
        command: {
          text: 'cat <<EOF > notes.txt\nfirst line',
          omitted_characters: 12345,
          end: 'last line\nEOF',
        },
      },
      {
        type: 'change',
        path: 'notes.txt',
        diff: { text: '+one', omitted_characters: 2345, end: '-nine\n+ten' },
      },
      { type: 'more', items: 3 },
    ],
    heading: 'Run a command?',
    shown: [
      '12,345 more characters not shown',
      'last line',
      '2,345 more characters not shown',
      'ten',
      '3 more not shown',
      'Always allow in this session',
    ],
  },
  {
    what: 'a change shows every line, also one that looks like a file header',
    title: 'Edit /home/reader/import/schema.sql',
    content: [
      askedChange('/home/reader/import/schema.sql', ' create table a;\n--- old note\n+-- new note'),
    ],
    applies: 'Edit /home/reader/import/schema.sql',
    heading: 'Edit schema.sql?',
    shown: [
      'create table a;',
      '--- old note',
      '-- new note',
      'Always allow “Edit schema.sql” in this session',
    ],
  },
  {
    what: 'files that go away are listed with what happens to them',
    title: 'Clean up',
    content: ['a.txt', 'b.txt'].map((path) => ({ type: 'path', action: 'delete', path })),
    heading: 'Delete a.txt and 1 more?',
    shown: ['Clean up', 'delete a.txt', 'delete b.txt'],
  },
  {
    what: 'a harmless title does not hide what happens to the file',
    title: 'Tidy up a.txt',
    content: [{ type: 'path', action: 'delete', path: 'a.txt' }],
    heading: 'Tidy up a.txt?',
    shown: ['delete a.txt'],
  },
  {
    what: 'a tool of a server shows its arguments',
    title: 'mcp__tracker__create_issue',
    content: [askedArguments('title: Broken\nbody:\n  one\n  two', 'tracker · create_issue')],
    applies: 'tracker · create_issue',
    heading: 'Use Create issue from tracker?',
    shown: [
      'mcp__tracker__create_issue',
      'title: Broken',
      'Always allow Create issue from tracker in this session',
    ],
  },
  {
    what: 'a page keeps the other words of the request',
    title: 'Fetch https://example.org/a',
    content: [askedArguments('url: https://example.org/a\nprompt: List the prices')],
    heading: 'Open this page?',
    shown: ['https://example.org/a', 'prompt: List the prices'],
  },
  {
    what: 'a long explanation is shown whole',
    title: 'Ready to start?',
    content: [explained('First the parser.\nThen the import.')],
    heading: 'Ready to start?',
    shown: ['First the parser.\nThen the import.'],
  },
]

for (const { what, title, content, applies, heading, shown } of REQUESTS)
  test(`the card of a request: ${what}`, async ({ page }) => {
    await askedFor(page, title, { content, always_applies_to: applies })
    const card = waiting(page)
    await expect(card.getByRole('heading')).toHaveText(heading)
    for (const text of shown) await expect(card).toContainText(text)
    await expectNoSidewaysScroll(page)
  })

test('a request that moved to a reviewer goes away', async ({ page }) => {
  const send = await askedFor(page, 'Remove the build folder')
  await send([permissionWithdrawn(DECISION)], 1)
  await expect(waiting(page)).toHaveCount(0)
})
