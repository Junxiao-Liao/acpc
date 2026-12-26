import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { readableFields } from '../timeline/readableFields'
import type { ToolCall } from '../timeline/toolCall'
import { CommandBlock } from './CommandBlock'
import { inputBeyond, shownCommand, stepKind } from './callDetails'
import { DiffView } from './DiffView'
import { ImagePreviewStrip } from './ImagePreviewStrip'
import { OutputBlock } from './OutputBlock'
import { stepText } from './stepText'

const LONGEST_COMMAND_IN_HEADING = 100

const hasOutput = (call: ToolCall): boolean => call.output.trim() !== ''

const isCommand = (call: ToolCall): boolean => stepKind(call) === 'run'

const showsOutput = (call: ToolCall): boolean =>
  hasOutput(call) && (call.changes.length === 0 || call.status === 'failed')

const inputText = (call: ToolCall, folder: string | undefined): string =>
  readableFields(
    stepKind(call) === 'use'
      ? call.input
      : inputBeyond(stepText(call, folder).object, call.input, folder),
  )

const showsInput = (call: ToolCall, folder: string | undefined): boolean =>
  call.changes.length === 0 &&
  (stepKind(call) === 'use' || !hasOutput(call)) &&
  inputText(call, folder) !== ''

const commandText = (call: ToolCall): string => shownCommand(call).trim() || call.title

const commandInHeading = (call: ToolCall): boolean => {
  const command = commandText(call)
  return !command.includes('\n') && command.length <= LONGEST_COMMAND_IN_HEADING
}

export const showsImagesUnderHeading = (call: ToolCall): boolean =>
  call.images.length > 0 && stepKind(call) === 'read'

const hidesImages = (call: ToolCall): boolean =>
  call.images.length > 0 && !showsImagesUnderHeading(call)

export const headingIsWhole = (call: ToolCall): boolean =>
  !isCommand(call) || commandInHeading(call)

export const hasStepDetail = (call: ToolCall, folder: string | undefined): boolean =>
  hidesImages(call) ||
  (isCommand(call)
    ? hasOutput(call) || !commandInHeading(call)
    : call.changes.length > 0 || showsOutput(call) || showsInput(call, folder))

export function StepDetail({ call }: { call: ToolCall }) {
  return (
    <div className="flex flex-col gap-2">
      {isCommand(call) ? <CommandDetail call={call} /> : <ToolDetail call={call} />}
      {hidesImages(call) && <ImagePreviewStrip images={call.images} />}
    </div>
  )
}

function CommandDetail({ call }: { call: ToolCall }) {
  if (!commandInHeading(call))
    return (
      <CommandBlock command={commandText(call)} output={call.output} outputCut={call.outputCut} />
    )
  return hasOutput(call) && <OutputBlock text={call.output} cut={call.outputCut} />
}

function ToolDetail({ call }: { call: ToolCall }) {
  const { folder } = useConversationContext()
  return (
    <>
      {call.changes.map((change) => (
        <DiffView key={JSON.stringify(change)} change={change} folder={folder} />
      ))}
      {showsInput(call, folder) && (
        <OutputBlock label={STRINGS.steps.input} text={inputText(call, folder)} />
      )}
      {showsOutput(call) && <OutputBlock text={call.output} cut={call.outputCut} />}
    </>
  )
}
