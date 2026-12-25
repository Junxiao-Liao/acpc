import { classNames } from '../../../interface/classNames'
import { POPUP_LABEL } from '../../../interface/overlays/popupStyles'
import { STRINGS } from '../../../strings'
import type { SlashCommandMatch } from '../slashCommands'
import { CompletionList, CompletionOption } from './CompletionList'
import { slashExtra, slashSource } from './composerCompletionUtils'

type SlashMenuPopupProps = {
  listId: string
  draft: string
  matches: readonly SlashCommandMatch[]
  selected: number
  setSelected: (index: number) => void
  activateSlash: (item: SlashCommandMatch) => void
}

export function SlashMenuPopup({
  listId,
  draft,
  matches,
  selected,
  setSelected,
  activateSlash,
}: SlashMenuPopupProps) {
  const firstOfHarness = matches.findIndex((item) => item.source.kind === 'harness')
  const sectioned = draft === '/' && firstOfHarness > 0
  return (
    <CompletionList listId={listId} label={STRINGS.chat.composer.commandsLabel}>
      {matches.map((item, index) => (
        <div key={`${item.source.kind}:${item.source.index}`} role="presentation">
          {sectioned && index === firstOfHarness && (
            <div className={POPUP_LABEL}>
              {STRINGS.chat.composer.harnessCommandsLabel(slashSource(item))}
            </div>
          )}
          <CompletionOption
            id={`${listId}-${index}`}
            selected={selected === index}
            onPoint={() => setSelected(index)}
            onChoose={() => activateSlash(item)}
          >
            <span className="shrink-0">
              <span className="font-medium">{item.displayToken}</span>
              <span className="text-text-tertiary">{slashExtra(item)}</span>
            </span>
            <span
              className={classNames(
                'min-w-0 flex-1 text-text-secondary',
                selected !== index && 'truncate',
              )}
            >
              {item.description ?? ''}
            </span>
          </CompletionOption>
        </div>
      ))}
    </CompletionList>
  )
}
