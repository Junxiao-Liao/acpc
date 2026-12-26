import { Combobox } from '@base-ui/react/combobox'
import { Check, Search } from 'lucide-react'
import { type CSSProperties, useMemo, useRef, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { Spinner } from '../../interface/feedback/Spinner'
import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { useFocusOnMount } from '../../interface/focus'
import { Icon } from '../../interface/Icon'
import {
  POPUP_LABEL,
  POPUP_ROW,
  POPUP_SEARCH,
  POPUP_SEARCH_INPUT,
} from '../../interface/overlays/popupStyles'
import { STRINGS } from '../../strings'
import { agentInHarness, effortName, harnessName } from './agentNames'
import {
  type EffortControl,
  type ModelChoice,
  type ModelGroup,
  type ModelSource,
  sameModel,
} from './modelChoices'
import { useModelGroups } from './useModelGroups'
import { useRowsWhileScrolling } from './useRowsWhileScrolling'

type ModelMenuContentProps = {
  source: ModelSource
  current: { harness?: string | null; model?: string | null }
  effort?: EffortControl
  confirmText?: string
  problem?: string
  typedHarness?: string
  onChoose: (choice: ModelChoice) => Promise<boolean>
  onClose: () => void
}

const TYPED = 'typed'

const sameChoice = (left: ModelChoice, right: ModelChoice): boolean =>
  left.harness === right.harness && left.id === right.id

function withTyped(
  groups: readonly ModelGroup[],
  harness: string | undefined,
  query: string,
): readonly ModelGroup[] {
  const id = query.trim()
  const known = groups.some(({ items }) =>
    items.some((item) => item.harness === harness && (item.id === id || item.name === id)),
  )
  if (harness === undefined || id === '' || known) return groups
  const typed = { harness, id, name: STRINGS.chat.modelSearch.typedModel(id), typed: true }
  return [...groups, { harness: '', items: [typed] }]
}

const placeOf = ({ harness, name }: ModelChoice) => `${harness} ${name}`

const choiceOf = (
  groups: readonly ModelGroup[],
  current: ModelMenuContentProps['current'],
): ModelChoice | null =>
  groups.flatMap(({ items }) => items).find((choice) => sameModel(current, choice)) ?? null

function sharedNames(groups: readonly ModelGroup[]): ReadonlySet<string> {
  const seen = new Set<string>()
  const places = groups.flatMap(({ items }) => items).map(placeOf)
  return new Set(places.filter((place) => seen.size === seen.add(place).size))
}

const switchedTo = ({ harness, id, name }: ModelChoice, current?: string | null): string =>
  harness === current ? name : (agentInHarness({ harness, model: id, givenName: name }) ?? name)

function ConfirmChoice({
  title,
  text,
  working,
  onCancel,
  onConfirm,
}: {
  title: string
  text: string
  working: boolean
  onCancel: () => void
  onConfirm: () => void
}) {
  const confirm = useFocusOnMount<HTMLButtonElement>()
  return (
    <div className="p-4">
      <p className="font-medium wrap-anywhere">{title}</p>
      <p className="mt-1 text-text-secondary">{text}</p>
      <div className="mt-4 flex justify-end gap-2">
        <Button size="small" onClick={onCancel}>
          {STRINGS.common.actions.cancel}
        </Button>
        <Button ref={confirm} size="small" variant="primary" working={working} onClick={onConfirm}>
          {STRINGS.chat.modelSearch.confirmSwitch}
        </Button>
      </div>
    </div>
  )
}

function SearchModels({ working }: { working: boolean }) {
  const input = useFocusOnMount<HTMLInputElement>()
  return (
    <div className={POPUP_SEARCH}>
      <Icon icon={Search} />
      <Combobox.Input
        ref={input}
        aria-label={STRINGS.chat.modelSearch.searchModels}
        placeholder={STRINGS.chat.modelSearch.searchModels}
        className={POPUP_SEARCH_INPUT}
      />
      {working && <Spinner />}
    </div>
  )
}

function ModelRow({
  choice,
  nameShared,
  disabled,
  onChoose,
}: {
  choice: ModelChoice
  nameShared: boolean
  disabled: boolean
  onChoose: () => void
}) {
  return (
    <Combobox.Item value={choice} disabled={disabled} onClick={onChoose} className={POPUP_ROW}>
      <span className="min-w-0 flex-1 wrap-anywhere">{choice.name}</span>
      {nameShared && (
        <span className="max-w-2/5 truncate text-meta text-text-tertiary">{choice.id}</span>
      )}
      <Combobox.ItemIndicator className="text-accent">
        <Icon icon={Check} />
      </Combobox.ItemIndicator>
    </Combobox.Item>
  )
}

function useSearch() {
  const results = useRef<HTMLDivElement>(null)
  const [query, setQuery] = useState('')
  const [height, setHeight] = useState<number>()
  const search = (next: string) => {
    if (query === '') setHeight(results.current?.clientHeight)
    if (next === '') setHeight(undefined)
    setQuery(next)
  }
  return { query, search, results, height }
}

export function ModelMenuContent({
  source,
  current,
  effort,
  confirmText,
  problem,
  typedHarness,
  onChoose,
  onClose,
}: ModelMenuContentProps) {
  const { query, search, results, height } = useSearch()
  const [pending, setPending] = useState<ModelChoice | null>(null)
  const [working, setWorking] = useState(false)
  const { groups, guidance, working: searching } = useModelGroups(source, query)
  const shown = useMemo(
    () => withTyped(groups ?? [], typedHarness, query),
    [groups, typedHarness, query],
  )
  const shared = useMemo(() => sharedNames(shown), [shown])
  const { rows, end } = useRowsWhileScrolling(shown, query, (choice) => sameModel(current, choice))

  const apply = async (choice: ModelChoice) => {
    setWorking(true)
    const accepted = await onChoose(choice)
    setWorking(false)
    setPending(null)
    if (accepted) onClose()
  }
  const choose = (choice: ModelChoice) => {
    if (sameModel(current, choice)) onClose()
    else if (confirmText === undefined) void apply(choice)
    else setPending(choice)
  }

  if (pending !== null && confirmText !== undefined)
    return (
      <ConfirmChoice
        title={STRINGS.chat.modelSearch.switchTo(switchedTo(pending, current.harness))}
        text={confirmText}
        working={working}
        onCancel={() => setPending(null)}
        onConfirm={() => void apply(pending)}
      />
    )

  return (
    <Combobox.Root
      inline
      open
      filteredItems={rows}
      value={choiceOf(shown, current)}
      isItemEqualToValue={sameChoice}
      inputValue={query}
      onInputValueChange={search}
      autoHighlight
    >
      <SearchModels working={working || searching} />
      {(problem ?? guidance) !== undefined && (
        <p role="status" className="px-3.5 pt-3 text-meta text-text-secondary">
          {problem ?? guidance}
        </p>
      )}
      <div ref={results} className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <div
          style={{ '--height-before-search': `${height ?? 0}px` } as CSSProperties}
          className="p-1.5 group-data-[side=top]/popover:min-h-(--height-before-search)"
        >
          {!searching && (
            <Combobox.Empty>
              <p className="px-2.5 py-4 text-text-tertiary">
                {STRINGS.chat.modelSearch.noMatchingModels}
              </p>
            </Combobox.Empty>
          )}
          <Combobox.List aria-label={STRINGS.chat.modelSearch.matchingModels}>
            {(group: ModelGroup) => (
              <Combobox.Group
                key={group.items[0]?.typed === true ? TYPED : group.harness}
                items={group.items}
              >
                {group.harness !== '' && (
                  <Combobox.GroupLabel className={POPUP_LABEL}>
                    {harnessName(group.harness)}
                  </Combobox.GroupLabel>
                )}
                <Combobox.Collection>
                  {(choice: ModelChoice) => (
                    <ModelRow
                      key={choice.id}
                      choice={choice}
                      nameShared={shared.has(placeOf(choice))}
                      disabled={working}
                      onChoose={() => choose(choice)}
                    />
                  )}
                </Combobox.Collection>
              </Combobox.Group>
            )}
          </Combobox.List>
        </div>
        {end !== undefined && <div ref={end} />}
      </div>
      {effort !== undefined && effort.options.length > 0 && (
        <div className="shrink-0 border-t border-border px-3.5 pt-2.5 pb-3">
          <p className="pb-1.5 text-note font-medium text-text-tertiary">
            {STRINGS.chat.modelSearch.effort}
          </p>
          <SegmentedControl
            label={STRINGS.chat.modelSearch.effort}
            value={effort.current ?? null}
            options={effort.options.map(({ value, name }) => ({
              value,
              label: effortName(value, name),
            }))}
            onChange={(value) => void effort.onChange(value)}
          />
        </div>
      )}
    </Combobox.Root>
  )
}
