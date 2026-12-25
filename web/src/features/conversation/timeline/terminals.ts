import { keepEnd, type ToolCall } from './toolCall'
import { type Fields, firstNumber, firstText, record } from './values'

export type Terminal = { command?: string; output: string; outputCut: boolean; exitCode?: number }

const BASE64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/

function decoded(value: unknown): string {
  if (typeof value !== 'string') return ''
  if (!BASE64.test(value)) return value
  const bytes = Uint8Array.from(atob(value), (character) => character.charCodeAt(0))
  return new TextDecoder().decode(bytes)
}

const exitCodeOf = (update: Fields): number | undefined => {
  const status = record(update.exitStatus)
  return firstNumber(status?.exitCode, status?.exit_code, update.exitCode, update.exit_code)
}

export const terminalId = (update: Fields): string | undefined =>
  firstText(update.terminalId, update.terminal_id)

export function terminalAfter(previous: Terminal | undefined, update: Fields): Terminal {
  const known = previous ?? { output: '', outputCut: false }
  const next = {
    ...known,
    command: firstText(update.command) ?? known.command,
    exitCode: exitCodeOf(update) ?? known.exitCode,
  }
  if (update.sessionUpdate === 'terminal_output_chunk') {
    const kept = keepEnd(known.output + decoded(update.data))
    return { ...next, ...kept, outputCut: known.outputCut || kept.outputCut }
  }
  return Object.hasOwn(update, 'output')
    ? { ...next, ...keepEnd(decoded(record(update.output)?.data)) }
    : next
}

export function toolCallWithTerminal(call: ToolCall, terminal: Terminal): ToolCall {
  return {
    ...call,
    output: terminal.output,
    outputCut: terminal.outputCut,
    exitCode: terminal.exitCode ?? call.exitCode,
    terminalCommand: terminal.command ?? call.terminalCommand,
  }
}
