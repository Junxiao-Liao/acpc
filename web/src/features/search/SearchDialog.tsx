import { Autocomplete } from '@base-ui/react/autocomplete'
import { Dialog } from '@base-ui/react/dialog'
import { Search } from 'lucide-react'
import { useRef, useState } from 'react'

import { classNames } from '../../interface/classNames'
import { Spinner } from '../../interface/feedback/Spinner'
import { useFocusOnMount } from '../../interface/focus'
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
import { type LoadMore, useAllPages } from './useAllPages'
import { useShownResults } from './useShownResults'

function ResultRow({ item, onChoose }: { item: SearchItem; onChoose: () => void }) {
  return (
    <Autocomplete.Item
      value={item}
      title={item.folder}
      onClick={onChoose}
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

function SearchInput({ label, loading }: { label: string; loading: boolean }) {
  return (
    <div className={SEARCH_LINE}>
      <Icon icon={Search} size="medium" className="text-text-tertiary" />
      <Autocomplete.Input
        ref={useFocusOnMount<HTMLInputElement>()}
        aria-label={label}
        placeholder={label}
        className={SEARCH_INPUT}
      />
      {loading && <Spinner />}
    </div>
  )
}

const joinedText = ({ title, detail, folder }: SearchItem): string =>
  joinParts([title, folder ?? detail], ' ')

const matchingGroups = (groups: readonly SearchGroup[], query: string): readonly SearchGroup[] =>
  groups
    .map(({ label, items }) => ({
      label,
      items: items.filter((item) => matchesEveryWord(joinedText(item), query)),
    }))
    .filter(({ items }) => items.length > 0)

const countOf = (groups: readonly SearchGroup[]): number =>
  groups.reduce((count, { items }) => count + items.length, 0)

export type SearchProps = {
  label: string
  groups: () => readonly SearchGroup[]
  loadMore?: LoadMore
  onClose: () => void
}

export function SearchDialog({ label, groups, loadMore, onClose }: SearchProps) {
  const [focusedBefore] = useState(() => document.activeElement)
  const chosen = useRef(false)
  const focusAfter = () => {
    if (chosen.current) return false
    return focusedBefore instanceof HTMLElement && focusedBefore.isConnected ? focusedBefore : true
  }
  const choose = ({ route }: SearchItem) => {
    chosen.current = true
    onClose()
    goTo(route)
  }
  const [query, setQuery] = useState('')
  const loading = useAllPages(loadMore, query)
  const found = matchingGroups(groups(), query)
  const { shown, end } = useShownResults(query)
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className={classNames(BACKDROP, 'z-40')} />
        <Dialog.Popup
          aria-label={STRINGS.frame.search}
          finalFocus={focusAfter}
          className={classNames(SEARCH_SURFACE, POPUP_MOTION)}
        >
          <Autocomplete.Root
            inline
            open
            items={found}
            limit={shown}
            filter={null}
            value={query}
            onValueChange={setQuery}
            autoHighlight="always"
            itemToStringValue={joinedText}
          >
            <SearchInput label={label} loading={loading} />
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-2">
              {!loading && (
                <Autocomplete.Empty>
                  <p className="px-2.5 py-8 text-center text-text-tertiary">
                    {STRINGS.frame.searchDialog.nothing}
                  </p>
                </Autocomplete.Empty>
              )}
              <Autocomplete.List aria-label={STRINGS.frame.searchDialog.results}>
                {(group: SearchGroup) => (
                  <Autocomplete.Group key={group.label} items={group.items} className="pb-1">
                    <Autocomplete.GroupLabel className={POPUP_LABEL}>
                      {group.label}
                    </Autocomplete.GroupLabel>
                    <Autocomplete.Collection>
                      {(item: SearchItem) => (
                        <ResultRow key={item.key} item={item} onChoose={() => choose(item)} />
                      )}
                    </Autocomplete.Collection>
                  </Autocomplete.Group>
                )}
              </Autocomplete.List>
              {countOf(found) > shown && <div ref={end} />}
            </div>
          </Autocomplete.Root>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
