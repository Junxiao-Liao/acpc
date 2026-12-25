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
  POPUP_SURFACE,
} from '../../interface/overlays/popupStyles'
import { joinParts, STRINGS } from '../../strings'
import { goTo } from '../navigation/useRoute'
import { matchesEveryWord } from './matchesEveryWord'
import type { SearchGroup, SearchItem } from './searchItems'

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
  loadMore,
  onClose,
}: {
  label: string
  groups: readonly SearchGroup[]
  loadMore?: () => Promise<void>
  onClose: () => void
}) {
  useAllPages(loadMore)
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className={classNames(BACKDROP, 'z-40')} />
        <Dialog.Popup
          aria-label={STRINGS.frame.search}
          className={classNames(
            POPUP_SURFACE,
            POPUP_MOTION,
            'fixed inset-x-3 top-3 z-40 mx-auto flex max-h-[min(34rem,calc(100dvh-1.5rem))] max-w-160 flex-col overflow-hidden md:top-[12vh]',
          )}
        >
          <Autocomplete.Root
            inline
            open
            items={groups}
            limit={SHOWN_RESULTS}
            autoHighlight="always"
            itemToStringValue={joinedText}
            filter={(item: SearchItem, query) => matchesEveryWord(joinedText(item), query)}
          >
            <div className="flex items-center gap-3 border-b border-border px-4">
              <Icon icon={Search} size="medium" className="text-text-tertiary" />
              <Autocomplete.Input
                aria-label={label}
                placeholder={label}
                className="h-13 min-w-0 flex-1 bg-transparent text-[0.9375rem] outline-none touch:text-[1rem]"
              />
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
