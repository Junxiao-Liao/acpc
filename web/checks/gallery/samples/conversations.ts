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
import { FAILING_OUTPUT, LONG_COMMAND, NEW_PARSER, OLD_PARSER, REPAIR_ANSWER } from './texts'

const REPAIR_QUESTION =
  'The nightly import loses rows when a station code changes. Can you find the cause and add a check for it?'

const investigation = [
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
  ])
}

export function approvalConversation(sessionId: string, decisionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('codex', 'gpt-5.5'),
    asked('turn-1', 'Put the repaired import on the build server.'),
    ...investigation.slice(1, 3),
    answered('message-1', 'The checks pass. I will copy the release and switch the link.'),
    {
      kind: 'permission_requested',
      card: {
        decision_id: decisionId,
        title: LONG_COMMAND,
        can_approve: true,
        can_deny: true,
        can_always_this_session: true,
      },
    },
  ])
}

export function questionConversation(sessionId: string, decisionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'Set up a weekly report of the import.'),
    answered('message-1', 'Two things decide how I build it.'),
    {
      kind: 'elicitation_requested',
      card: { decision_id: decisionId, message: 'How should the weekly report be sent?' },
    },
  ])
}

export const questionForm = (decisionId: string) => ({
  card: { decision_id: decisionId, message: 'How should the weekly report be sent?' },
  fields: [
    {
      name: 'channel',
      kind: 'string',
      required: true,
      title: 'Where should it go?',
      choices: [
        { value: 'mail', label: 'By mail', description: 'One message every Monday morning' },
        { value: 'page', label: 'As a page', description: 'A page that is always up to date' },
        { value: 'file', label: 'As a file', description: 'A CSV file in the reports folder' },
      ],
    },
    {
      name: 'days',
      kind: 'array',
      required: false,
      title: 'Which days should it cover?',
      choices: [
        { value: 'week', label: 'Monday to Friday' },
        { value: 'weekend', label: 'Saturday and Sunday' },
      ],
    },
    { name: 'note', kind: 'string', required: false, title: 'Anything else?', choices: [] },
  ],
})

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

export function artifactConversation(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'Make a small page with the rows per run.'),
    answered(
      'message-1',
      `Here is the page.\n\n\`\`\`html\n${PAGE_SOURCE}\n\`\`\`\n\nIt has no script and loads nothing from outside.`,
    ),
    finished('turn-1'),
  ])
}
