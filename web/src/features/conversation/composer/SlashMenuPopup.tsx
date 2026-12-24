import { STRINGS } from '../../../strings'
import type { SlashCommandMatch } from '../slashCommands'
import { slashLabel, slashSource } from './composerCompletionUtils'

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
  const hasBuiltinSlash = matches.some((item) => item.source.kind === 'builtin')
  const hasHarnessSlash = matches.some((item) => item.source.kind === 'harness')
  const useSlashSections = draft === '/' && hasBuiltinSlash && hasHarnessSlash
  let slashSectionInserted = false
  const selectedSlash = matches[Math.min(selected, matches.length - 1)]

  return (
    <div
      className="composer-completion"
      role="listbox"
      id={listId}
      aria-label={STRINGS.chat.composer.commandsLabel}
    >
      {matches.map((item, index) => {
        const section = useSlashSections && !slashSectionInserted && item.source.kind === 'harness'
        if (section) slashSectionInserted = true
        return (
          <div key={`${item.source.kind}:${item.source.index}`} className="completion-row-group">
            {section && (
              <div className="completion-section">
                {STRINGS.chat.composer.harnessCommandsLabel(slashSource(item))}
              </div>
            )}
            <button
              type="button"
              id={`${listId}-${index}`}
              role="option"
              aria-selected={selected === index}
              data-highlighted={selected === index}
              className="completion-row"
              onMouseEnter={() => setSelected(index)}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => activateSlash(item)}
            >
              <span className="completion-token">{slashLabel(item)}</span>
              <span className="completion-badge">{slashSource(item)}</span>
              <span className="completion-description">{item.description ?? ''}</span>
            </button>
          </div>
        )
      })}
      <div className="completion-footer">
        {selectedSlash !== undefined && (
          <div className="completion-detail">
            {slashLabel(selectedSlash)} [{slashSource(selectedSlash)}]
            {selectedSlash.description !== undefined && <div>{selectedSlash.description}</div>}
          </div>
        )}
        <div className="popover-hint">{STRINGS.chat.composer.slashHint}</div>
      </div>
    </div>
  )
}
