import { investigation } from './conversations'
import {
  answered,
  asked,
  askedArguments,
  askedChange,
  askedCommand,
  diffContent,
  eventLog,
  explained,
  harnessBound,
  permissionRequested,
  permissionResolved,
  type SampleEvent,
  tool,
} from './eventLog'
import { LONG_COMMAND, NEW_PARSER, OLD_PARSER, PARSER_CHANGE } from './texts'

const CARD_TITLE_LENGTH = 200

const EDITED = 'Edit /home/reader/import/src/stations.rs'

const MESSAGE_TO_THE_TEAM = `channel: timetables
text: The nightly import keeps renamed stations now. Please look at the numbers of 14 December.
notify: true`

export function approvalConversation(sessionId: string, decisionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('codex', 'gpt-5.5'),
    asked('turn-1', 'Put the repaired import on the build server.'),
    ...investigation.slice(1, 3),
    tool({
      id: 'run-1',
      title: 'cargo build --release --bin import',
      kind: 'execute',
      input: { command: 'cargo build --release --bin import' },
      output: { exit_code: 0 },
    }),
    permissionRequested('allowed-before', 'cargo build --release --bin import', {
      content: [askedCommand('cargo build --release --bin import')],
      always_applies_to: 'cargo build …',
    }),
    permissionResolved('allowed-before', 'approve'),
    answered('message-1', 'The checks pass. I will copy the release and switch the link.'),
    tool({
      id: 'run-2',
      title: LONG_COMMAND,
      kind: 'execute',
      status: 'pending',
      input: {
        command: LONG_COMMAND,
        description: 'Copies the new release to the build server and starts it',
      },
    }),
    permissionRequested(decisionId, `${LONG_COMMAND.slice(0, CARD_TITLE_LENGTH)}…`, {
      can_always_this_session: false,
      content: [
        askedCommand(LONG_COMMAND),
        explained('Copies the new release to the build server and starts it'),
      ],
    }),
  ])
}

export function severalApprovals(sessionId: string): SampleEvent[] {
  return eventLog(sessionId, [
    harnessBound('claude', 'claude-opus-5'),
    asked('turn-1', 'Trim the station codes and tell the team when it is done.'),
    answered('message-1', 'One line has to change. Then I write to the team.'),
    tool({
      id: 'edit-1',
      title: EDITED,
      kind: 'edit',
      status: 'pending',
      path: '/home/reader/import/src/stations.rs',
      line: 31,
      content: [diffContent('/home/reader/import/src/stations.rs', OLD_PARSER, NEW_PARSER)],
    }),
    tool({
      id: 'send-1',
      title: 'mcp__chat__send_message',
      kind: 'other',
      status: 'pending',
      input: {
        channel: 'timetables',
        text: 'The nightly import keeps renamed stations now. Please look at the numbers of 14 December.',
        notify: true,
      },
    }),
    tool({
      id: 'run-1',
      title: 'git push origin main',
      kind: 'execute',
      status: 'pending',
      input: { command: 'git push origin main' },
    }),
    permissionRequested('edit-approval', EDITED, {
      content: [askedChange('/home/reader/import/src/stations.rs', PARSER_CHANGE)],
      always_applies_to: EDITED,
    }),
    permissionRequested('send-approval', 'mcp__chat__send_message', {
      can_always_this_session: false,
      content: [askedArguments(MESSAGE_TO_THE_TEAM, 'chat · send_message')],
    }),
    permissionRequested('push-approval', 'git push origin main', {
      origin: 'worker count-check',
      content: [askedCommand('git push origin main')],
      always_applies_to: 'git push …',
    }),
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
      name: 'channel_other',
      kind: 'string',
      required: false,
      title: 'Another way to send it',
      choices: [],
      part_of: { question: 'channel', part: 'own_answer' },
    },
    {
      name: 'channel_note',
      kind: 'string',
      required: false,
      title: 'A note about sending',
      choices: [],
      part_of: { question: 'channel', part: 'note' },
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
    {
      name: 'days_other',
      kind: 'string',
      required: false,
      title: 'Other days',
      choices: [],
      part_of: { question: 'days', part: 'own_answer' },
    },
    { name: 'note', kind: 'string', required: false, title: 'Anything else?', choices: [] },
  ],
})
