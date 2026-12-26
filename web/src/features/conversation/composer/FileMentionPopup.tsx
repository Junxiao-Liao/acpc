import { classNames } from '../../../interface/classNames'
import { POPUP_LABEL } from '../../../interface/overlays/popupStyles'
import { STRINGS } from '../../../strings'
import { CompletionList, CompletionOption } from './CompletionList'
import type { ComposerFileMatch } from './composerTypes'

type FileMentionPopupProps = {
  listId: string
  matches: readonly ComposerFileMatch[]
  loading: boolean
  notAllSearched: boolean
  selected: number
  setSelected: (index: number) => void
  acceptFile: (path: string) => void
}

export function FileMentionPopup({
  listId,
  matches,
  loading,
  notAllSearched,
  selected,
  setSelected,
  acceptFile,
}: FileMentionPopupProps) {
  return (
    <CompletionList listId={listId} label={STRINGS.chat.composer.filesLabel}>
      {matches.length === 0 && (
        <p className={classNames(POPUP_LABEL, 'py-2')}>
          {loading ? STRINGS.chat.composer.loadingFiles : STRINGS.chat.composer.noFiles}
        </p>
      )}
      {matches.map((item, index) => {
        const nameStart = item.path.lastIndexOf('/') + 1
        return (
          <CompletionOption
            key={item.path}
            id={`${listId}-${index}`}
            selected={selected === index}
            onPoint={() => setSelected(index)}
            onChoose={() => acceptFile(item.path)}
          >
            <span className="min-w-0 wrap-anywhere">
              <span className="text-text-tertiary">{item.path.slice(0, nameStart)}</span>
              <span className={item.deprioritized === true ? 'text-text-secondary' : 'font-medium'}>
                {item.path.slice(nameStart)}
              </span>
            </span>
          </CompletionOption>
        )
      })}
      {notAllSearched && (
        <p className={classNames(POPUP_LABEL, 'py-2')}>
          {STRINGS.chat.composer.notAllFilesSearched}
        </p>
      )}
    </CompletionList>
  )
}
