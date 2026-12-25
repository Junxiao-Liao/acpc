import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { readableFields } from '../timeline/readableFields'
import type { ToolCall } from '../timeline/toolCall'
import { CommandBlock } from './CommandBlock'
import { commandOf, stepKind } from './callDetails'
import { DiffView } from './DiffView'
import { OutputBlock } from './OutputBlock'

const hasOutput = (call: ToolCall): boolean => call.output.trim() !== ''

const isCommand = (call: ToolCall): boolean => stepKind(call) === 'run'

const showsOutput = (call: ToolCall): boolean =>
  hasOutput(call) && (call.changes.length === 0 || call.status === 'failed')

const showsInput = (call: ToolCall): boolean =>
  readableFields(call.input) !== '' &&
  call.changes.length === 0 &&
  (stepKind(call) === 'use' || !hasOutput(call))

export const hasStepDetail = (call: ToolCall): boolean =>
  isCommand(call) || call.changes.length > 0 || showsOutput(call) || showsInput(call)

export function StepDetail({ call, whole = false }: { call: ToolCall; whole?: boolean }) {
  const { folder } = useConversationContext()
  if (isCommand(call))
    return (
      <CommandBlock
        command={commandOf(call) ?? call.title}
        output={call.output}
        outputCut={call.outputCut}
        whole={whole}
      />
    )
  return (
    <div className="flex flex-col gap-2">
      {call.changes.map((change) => (
        <DiffView key={JSON.stringify(change)} change={change} folder={folder} whole={whole} />
      ))}
      {showsInput(call) && (
        <OutputBlock label={STRINGS.steps.input} text={readableFields(call.input)} whole={whole} />
      )}
      {showsOutput(call) && <OutputBlock text={call.output} cut={call.outputCut} />}
    </div>
  )
}
