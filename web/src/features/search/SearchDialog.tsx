import { Autocomplete } from '@base-ui/react/autocomplete'
import { Dialog } from '@base-ui/react/dialog'
import { Search } from 'lucide-react'
import { useEffect, useRef } from 'react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import {
  BACKDROP,
  POPUP_LABEL,
  POPUP_MOTION,
  POPUP_ROW,
} from '../../interface/overlays/popupStyles'
import { joinParts, STRINGS } from '../../strings'
import { goTo } from '../navigation/useRoute'
import { matchesEveryWord } from './matchesEveryWord'
import type { SearchGroup, SearchItem } from './searchItems'
import { SEARCH_INPUT, SEARCH_LINE, SEARCH_SURFACE } from './searchStyles'

const SHOWN_RESULTS = 80
const PAGES_LOADED_WHILE_OPEN = 20

function useAllPages(load: (() => Promise<void>) | undefined) {
  const loaded = useRef(0)
  const running = useRef(false)
  useEffect(() => {
    if (load === undefined || running.current || loaded.current >= PAGES_LOADED_WHILE_OPEN) return
    running.current = true
    loaded.current += 1
    void load().finally(() => {
      running.current = false
    })
  })
}

function ResultRow({ item, onClose }: { item: SearchItem; onClose: () => void }) {
  return (
    <Autocomplete.Item
      value={item}
      title={item.folder}
      onClick={() => {
        onClose()
        goTo(item.route)
      }}
      className={classNames(POPUP_ROW, 'cursor-pointer')}
    >
      <Icon icon={item.icon} className="text-text-tertiary" />
      <span className="min-w-0 flex-1 truncate">{item.title}</span>
      {item.detail !== undefined && (
        <span className="max-w-2/5 truncate text-meta text-text-tertiary">{item.detail}</span>
      )}
    </Autocomplete.Item>
  )
}

export default function SearchDialog({
  label,
  groups,
  typed,
  loadMore,
  returnFocus,
  onClose,
}: {
  label: string
  typed: string
  groups: readonly SearchGroup[]
  loadMore?: () => Promise<void>
  returnFocus: () => HTMLElement | true
  onClose: () => void
}) {
  useAllPages(loadMore)
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className={classNames(BACKDROP, 'z-40')} />
        <Dialog.Popup
          aria-label={STRINGS.frame.search}
          finalFocus={returnFocus}
          className={classNames(SEARCH_SURFACE, POPUP_MOTION)}
        >
          <Autocomplete.Root
            inline
            open
            defaultValue={typed}
            items={groups}
            limit={SHOWN_RESULTS}
            autoHighlight="always"
            itemToStringValue={joinedText}
            filter={(item: SearchItem, query) => matchesEveryWord(joinedText(item), query)}
          >
            <div className={SEARCH_LINE}>
              <Icon icon={Search} size="medium" className="text-text-tertiary" />
              <Autocomplete.Input aria-label={label} placeholder={label} className={SEARCH_INPUT} />
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-2">
              <Autocomplete.Empty>
                <p className="px-2.5 py-8 text-center text-text-tertiary">
                  {STRINGS.frame.searchDialog.nothing}
                </p>
              </Autocomplete.Empty>
              <Autocomplete.List aria-label={STRINGS.frame.searchDialog.results}>
                {(group: SearchGroup) => (
                  <Autocomplete.Group key={group.label} items={group.items} className="pb-1">
                    <Autocomplete.GroupLabel className={POPUP_LABEL}>
                      {group.label}
                    </Autocomplete.GroupLabel>
                    <Autocomplete.Collection>
                      {(item: SearchItem) => (
                        <ResultRow key={item.key} item={item} onClose={onClose} />
                      )}
                    </Autocomplete.Collection>
                  </Autocomplete.Group>
                )}
              </Autocomplete.List>
            </div>
          </Autocomplete.Root>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

const joinedText = ({ title, detail, folder }: SearchItem): string =>
  joinParts([title, folder ?? detail], ' ')
