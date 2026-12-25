import { CopyButton } from '../../../interface/actions/CopyButton'
import { classNames } from '../../../interface/classNames'
import { ScrollArea } from '../../../interface/layout/ScrollArea'
import { STRINGS } from '../../../strings'
import { CODE_BLOCK, CODE_TEXT } from './blockStyles'

const ESCAPE = String.fromCharCode(27)
const BELL = String.fromCharCode(7)
const TERMINAL_CODES = new RegExp(
  `${ESCAPE}(?:\\[[0-9;?]*[ -/]*[@-~]|\\][^${ESCAPE}${BELL}]*(?:${BELL}|${ESCAPE}\\\\)?|[@-Z\\\\-_])`,
  'g',
)

export const plainOutput = (text: string): string =>
  text.replace(TERMINAL_CODES, '').replace(/\r\n?/g, '\n').trimEnd()

type OutputProps = { text: string; cut?: boolean; label?: string; whole?: boolean }

export function OutputText({
  text,
  cut = false,
  label = STRINGS.steps.output,
  whole = false,
}: OutputProps) {
  return (
    <>
      {cut && (
        <p className="border-b border-border px-3 py-1.5 text-note text-text-tertiary">
          {STRINGS.steps.outputCut}
        </p>
      )}
      <ScrollArea label={label} className={whole ? undefined : 'max-h-72'}>
        <pre className={CODE_TEXT}>{plainOutput(text)}</pre>
      </ScrollArea>
    </>
  )
}

export function CopyCorner({ text }: { text: string }) {
  return (
    <div className="absolute top-1 right-1 rounded-small bg-surface opacity-0 transition-opacity group-focus-within/block:opacity-100 group-hover/block:opacity-100 touch:opacity-100">
      <CopyButton text={text} />
    </div>
  )
}

export function OutputBlock({ text, cut, label, whole }: OutputProps) {
  return (
    <div className={classNames(CODE_BLOCK, 'group/block relative')}>
      <OutputText text={text} cut={cut} label={label} whole={whole} />
      <CopyCorner text={plainOutput(text)} />
    </div>
  )
}
