import { classNames } from '../../../interface/classNames'
import { ScrollArea } from '../../../interface/layout/ScrollArea'
import { STRINGS } from '../../../strings'
import { CODE_BLOCK, CODE_TEXT } from './blockStyles'
import { CopyCorner, OutputText } from './OutputBlock'

export function CommandBlock({
  command,
  output = '',
  outputCut,
  whole = false,
}: {
  command: string
  output?: string
  outputCut?: boolean
  whole?: boolean
}) {
  return (
    <div className={classNames(CODE_BLOCK, 'group/block relative')}>
      <ScrollArea
        label={STRINGS.steps.command}
        className={classNames('bg-surface-hover/60', !whole && 'max-h-48')}
      >
        <div className="flex">
          <span
            aria-hidden="true"
            className="py-2.5 pl-3 font-mono text-note leading-5 text-text-tertiary select-none"
          >
            $
          </span>
          <pre className={classNames(CODE_TEXT, 'min-w-0 flex-1 pl-2')}>{command}</pre>
        </div>
      </ScrollArea>
      {output.trim() !== '' && (
        <div className="border-t border-border">
          <OutputText text={output} cut={outputCut} />
        </div>
      )}
      <CopyCorner text={command} />
    </div>
  )
}
