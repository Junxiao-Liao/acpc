import {
  answered,
  asked,
  diffContent,
  eventLog,
  failed,
  finished,
  harnessBound,
  noticed,
  plan,
  queued,
  type SampleEvent,
  textContent,
  thought,
  tool,
  usage,
} from './eventLog'
import { FAILING_OUTPUT, LONG_ANSWER, NEW_PARSER, OLD_PARSER, REPAIR_ANSWER } from './texts'

const REPAIR_QUESTION =
  'The nightly import loses rows when a station code changes. Can you find the cause and add a check for it?'

export const investigation = [
  thought(
    'thought-1',
    'The count drops only on days with a renamed station. The comparison may see a different text than the one that was stored.',
  ),
  tool({
    id: 'read-1',
    title: 'Read import/stations.rs',
    kind: 'read',
    path: 'import/stations.rs',
    input: { path: 'import/stations.rs' },
    content: [textContent(OLD_PARSER)],
  }),
  tool({
    id: 'read-2',
    title: 'Read import/compare.rs',
    kind: 'read',
    path: 'import/compare.rs',
    input: { path: 'import/compare.rs' },
  }),
  tool({
    id: 'search-1',
    title: "Search 'trim()' in import",
    kind: 'search',
    input: { pattern: 'trim()', path: 'import' },
    content: [textContent('import/compare.rs:58: let code = row.code.trim();')],
  }),
]

const failingRun = tool({
  id: 'run-1',
  title: 'cargo test --test import',
  kind: 'execute',
  status: 'failed',
  input: { command: 'cargo test --test import' },
  output: { exit_code: 101 },
  content: [textContent(FAILING_OUTPUT)],
})

const repair = [
  tool({
    id: 'edit-1',
    title: 'Edit import/stations.rs',
    kind: 'edit',
    path: 'import/stations.rs',
    line: 31,
    content: [diffContent('import/stations.rs', OLD_PARSER, NEW_PARSER)],
  }),
  tool({
    id: 'run-2',
    title: 'cargo test --test import',
    kind: 'execute',
    input: { command: 'cargo test --test import' },
    output: { exit_code: 0 },
    content: [textContent('test result: ok. 3 passed; 0 failed; finished in 0.40s')],
  }),
]

export function repairConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('codex', 'gpt-5.5'),
    asked('turn-1', REPAIR_QUESTION),
    ...investigation,
    plan([
      ['Compare the stored and the parsed code', 'completed'],
      ['Trim once while parsing', 'completed'],
      ['Add a check with a changed code', 'completed'],
    ]),
    answered('message-1', 'I have a suspicion. A check that renames a station should show it.'),
    failingRun,
    ...repair,
    answered('message-2', REPAIR_ANSWER),
    usage(48_200, 256_000, 0.84),
    finished('turn-1'),
    noticed('Approvals are now asked for every command.'),
    asked('turn-2', 'Good. Which three days have to run again?'),
    answered('message-3', '12, 13 and 14 December. The runs before that had no renamed station.'),
    finished('turn-2'),
  ])
}

export function runningConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('codex', 'gpt-5.5'),
    asked('turn-1', REPAIR_QUESTION),
    ...investigation,
    plan([
      ['Compare the stored and the parsed code', 'completed'],
      ['Trim once while parsing', 'in_progress'],
      ['Add a check with a changed code', 'pending'],
    ]),
    answered('message-1', 'The comparison trims the code, the stored row does not. '),
    tool({
      id: 'run-1',
      title: 'cargo test --test import',
      kind: 'execute',
      status: 'in_progress',
      input: { command: 'cargo test --test import' },
    }),
    queued('turn-2', 'Also list the days that have to run again.'),
    queued('turn-3', 'And write one line for the release notes.'),
  ])
}

export function thinkingConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('codex', 'gpt-5.5'),
    asked('turn-1', REPAIR_QUESTION),
    thought(
      'thought-1',
      'The count drops only on days with a renamed station. The comparison may see a different text than the one that was stored.',
    ),
  ])
}

export function temporaryConversation(chatId: string): SampleEvent[] {
  return eventLog(chatId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'What do I write to a landlord who keeps the deposit?'),
    answered(
      'message-1',
      'Ask for a written list of what he deducts and set a date.\n\n1. Name the flat, the day you moved out and the amount.\n2. Ask for the bills behind each deduction.\n3. Give him two weeks, with the exact day.\n\nShall I write the letter?',
    ),
    finished('turn-1'),
  ])
}

export function failedConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'Compare the two timetables and list what differs.'),
    failed('turn-1', 'The harness ended before it answered: sign-in is needed.'),
  ])
}

const PAGE_SOURCE = `<!doctype html>
<html lang="en">
<style>body{font:16px system-ui;padding:2rem}td,th{padding:.4rem 1rem;text-align:left}</style>
<h1>Rows per run</h1>
<table><tr><th>Run</th><th>Rows</th></tr><tr><td>12 December</td><td>48,210</td></tr>
<tr><td>13 December</td><td>48,226</td></tr><tr><td>14 December</td><td>48,231</td></tr></table>
</html>`

const DIAGRAM_SOURCE = `flowchart TD
  start([Nightly run]) --> fetch[Fetch the export]
  fetch --> check{All rows there?}
  check -->|yes| write[(Write the table)]
  check -.->|no| retry[Fetch again]
  retry --> fetch
  subgraph Store
    write
  end`

const TABLE_SOURCE = `Run,Rows,Seconds
12 December,"48,210",41
13 December,"48,226",44
14 December,"48,231",43`

const NOTES_SOURCE = `# Hand-over

The nightly import runs again. **Nothing is left to repair.**

- The export is fetched twice at most
- Rows are counted before they are written

| Run | Rows |
| --- | --- |
| 14 December | 48,231 |

> Look at the count first when a run fails.

\`\`\`sh
cargo run -- import --check
\`\`\``

const fenced = (language: string, source: string) => `~~~${language}\n${source}\n~~~`

export function artifactConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'Make a small page with the rows per run.'),
    answered(
      'message-1',
      [
        `Here is the page.`,
        fenced('html', PAGE_SOURCE),
        'It has no script and loads nothing from outside.',
        fenced('mermaid', DIAGRAM_SOURCE),
        fenced('csv', TABLE_SOURCE),
        fenced('markdown', NOTES_SOURCE),
        fenced('json', '{"run":"14 December","rows":48231,"steps":["fetch","write"]}'),
      ].join('\n\n'),
    ),
    finished('turn-1'),
  ])
}

export function longCodeConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('codex', 'gpt-5.5'),
    asked('turn-1', 'Show me the whole nightly job as one script.'),
    answered('message-1', LONG_ANSWER),
    finished('turn-1'),
  ])
}

export const RUNNING_ATTEMPT = {
  status: 'generating',
  request_id: 'running-request',
  turn_id: 'running-turn',
  head: 1,
  prompt: 'Which of the two lists should the import use from now on?',
  start: 0,
  text: 'The **printed list** is older, but it is the one the ticket offices use. The import should',
}

export const LOST_ATTEMPT = {
  status: 'failed',
  request_id: 'lost-request',
  turn_id: 'lost-turn',
  head: 1,
  prompt: 'Which of the two lists should the import use from now on?',
  error: 'the server restarted before this reply was finished',
}
