import { STRINGS } from '../../../strings'
import type { ComposerFileMatch } from './Composer'

type FileMentionPopupProps = {
  listId: string
  matches: readonly ComposerFileMatch[]
  loading: boolean
  selected: number
  setSelected: (index: number) => void
  acceptFile: (path: string) => void
}

export function FileMentionPopup({
  listId,
  matches,
  loading,
  selected,
  setSelected,
  acceptFile,
}: FileMentionPopupProps) {
  const selectedFile = matches[Math.min(selected, matches.length - 1)]

  return (
    <div
      className="composer-completion"
      role="listbox"
      id={listId}
      aria-label={STRINGS.chat.composer.filesLabel}
    >
      {loading && matches.length === 0 && (
        <div className="completion-status">{STRINGS.chat.composer.loadingFiles}</div>
      )}
      {!loading && matches.length === 0 && (
        <div className="completion-status">{STRINGS.chat.composer.noFiles}</div>
      )}
      {matches.map((item, index) => (
        <button
          type="button"
          key={item.path}
          id={`${listId}-${index}`}
          role="option"
          aria-selected={selected === index}
          data-highlighted={selected === index}
          className={
            item.deprioritized === true
              ? 'completion-row completion-file completion-deprioritized'
              : 'completion-row completion-file'
          }
          onMouseEnter={() => setSelected(index)}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => acceptFile(item.path)}
        >
          <span className="completion-path">{item.path}</span>
        </button>
      ))}
      <div className="completion-footer">
        {selectedFile !== undefined && <div className="completion-detail">{selectedFile.path}</div>}
        <div className="popover-hint">{STRINGS.chat.composer.fileHint}</div>
      </div>
    </div>
  )
}
