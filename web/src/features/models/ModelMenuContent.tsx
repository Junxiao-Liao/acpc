import { Autocomplete } from '@base-ui/react/autocomplete'
import { Check, Search } from 'lucide-react'
import { useMemo, useState } from 'react'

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
import { matchesEveryWord } from '../search/matchesEveryWord'
import { agentInHarness, effortName, harnessName } from './agentNames'
import {
  type EffortControl,
  type ModelChoice,
  type ModelGroup,
  type ModelSource,
  sameModel,
} from './modelChoices'
import { useModelGroups } from './useModelGroups'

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

const searchedText = ({ name, id, harness }: ModelChoice) =>
  `${name} ${id} ${harness} ${harnessName(harness)}`

const matchesChoice = (choice: ModelChoice, query: string) =>
  choice.typed === true || matchesEveryWord(searchedText(choice), query)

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

function sharedNames(groups: readonly ModelGroup[]): ReadonlySet<string> {
  const places = groups.flatMap(({ items }) => items).map(placeOf)
  return new Set(places.filter((place, position) => places.indexOf(place) !== position))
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
      <Autocomplete.Input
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
  current,
  nameShared,
  disabled,
  onChoose,
}: {
  choice: ModelChoice
  current: boolean
  nameShared: boolean
  disabled: boolean
  onChoose: () => void
}) {
  return (
    <Autocomplete.Item
      value={choice}
      disabled={disabled}
      onClick={onChoose}
      aria-current={current ? 'true' : undefined}
      className={POPUP_ROW}
    >
      <span className="min-w-0 flex-1 wrap-anywhere">{choice.name}</span>
      {nameShared && (
        <span className="max-w-2/5 truncate text-meta text-text-tertiary">{choice.id}</span>
      )}
      {current && <Icon icon={Check} className="text-accent" />}
    </Autocomplete.Item>
  )
}

export default function ModelMenuContent({
  source,
  current,
  effort,
  confirmText,
  problem,
  typedHarness,
  onChoose,
  onClose,
}: ModelMenuContentProps) {
  const [query, setQuery] = useState('')
  const [pending, setPending] = useState<ModelChoice | null>(null)
  const [working, setWorking] = useState(false)
  const { groups, guidance } = useModelGroups(source, query)
  const shared = useMemo(() => sharedNames(groups ?? []), [groups])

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
    <Autocomplete.Root
      inline
      open
      items={withTyped(groups ?? [], typedHarness, query)}
      value={query}
      onValueChange={(next, details) => {
        if (details.reason !== 'item-press') setQuery(next)
      }}
      filter={source.kind === 'search' ? null : matchesChoice}
      itemToStringValue={searchedText}
      autoHighlight="always"
    >
      <SearchModels working={working || groups === null} />
      {(problem ?? guidance) !== undefined && (
        <p role="status" className="px-3.5 pt-3 text-meta text-text-secondary">
          {problem ?? guidance}
        </p>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1.5">
        {groups !== null && (
          <Autocomplete.Empty>
            <p className="px-2.5 py-4 text-text-tertiary">
              {STRINGS.chat.modelSearch.noMatchingModels}
            </p>
          </Autocomplete.Empty>
        )}
        <Autocomplete.List aria-label={STRINGS.chat.modelSearch.matchingModels}>
          {(group: ModelGroup) => (
            <Autocomplete.Group
              key={group.items[0]?.typed === true ? TYPED : group.harness}
              items={group.items}
            >
              {group.harness !== '' && (
                <Autocomplete.GroupLabel className={POPUP_LABEL}>
                  {harnessName(group.harness)}
                </Autocomplete.GroupLabel>
              )}
              <Autocomplete.Collection>
                {(choice: ModelChoice) => (
                  <ModelRow
                    key={choice.id}
                    choice={choice}
                    current={sameModel(current, choice)}
                    nameShared={shared.has(placeOf(choice))}
                    disabled={working}
                    onChoose={() => choose(choice)}
                  />
                )}
              </Autocomplete.Collection>
            </Autocomplete.Group>
          )}
        </Autocomplete.List>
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
    </Autocomplete.Root>
  )
}
