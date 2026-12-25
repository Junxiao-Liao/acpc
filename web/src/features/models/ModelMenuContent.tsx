import { Autocomplete } from '@base-ui/react/autocomplete'
import { Check, Search } from 'lucide-react'
import { useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { Spinner } from '../../interface/feedback/Spinner'
import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { Icon } from '../../interface/Icon'
import { POPUP_LABEL, POPUP_ROW } from '../../interface/overlays/popupStyles'
import { STRINGS } from '../../strings'
import { matchesEveryWord } from '../search/matchesEveryWord'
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
  onChoose: (choice: ModelChoice) => Promise<boolean>
  onClose: () => void
}

const searchedText = (choice: ModelChoice) => `${choice.name} ${choice.id} ${choice.harness}`

const matchesChoice = (choice: ModelChoice, query: string) =>
  matchesEveryWord(searchedText(choice), query)

function ConfirmChoice({
  choice,
  text,
  working,
  onCancel,
  onConfirm,
}: {
  choice: ModelChoice
  text: string
  working: boolean
  onCancel: () => void
  onConfirm: () => void
}) {
  return (
    <div className="p-4">
      <p className="font-medium wrap-anywhere">
        {STRINGS.chat.modelSearch.switchTo(choice.harness, choice.name)}
      </p>
      <p className="mt-1 text-text-secondary">{text}</p>
      <div className="mt-4 flex justify-end gap-2">
        <Button size="small" onClick={onCancel}>
          {STRINGS.common.actions.cancel}
        </Button>
        <Button size="small" variant="primary" working={working} onClick={onConfirm}>
          {STRINGS.chat.modelSearch.confirmSwitch}
        </Button>
      </div>
    </div>
  )
}

function ModelRow({
  choice,
  current,
  disabled,
  onChoose,
}: {
  choice: ModelChoice
  current: boolean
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
      {choice.name !== choice.id && (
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
  onChoose,
  onClose,
}: ModelMenuContentProps) {
  const [query, setQuery] = useState('')
  const [pending, setPending] = useState<ModelChoice | null>(null)
  const [working, setWorking] = useState(false)
  const { groups, guidance } = useModelGroups(source, query)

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
        choice={pending}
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
      items={groups ?? []}
      value={query}
      onValueChange={(next, details) => {
        if (details.reason !== 'item-press') setQuery(next)
      }}
      filter={source.kind === 'search' ? null : matchesChoice}
      itemToStringValue={searchedText}
      autoHighlight="always"
    >
      <div className="flex shrink-0 items-center gap-2.5 border-b border-border px-3.5">
        <Icon icon={Search} className="text-text-tertiary" />
        <Autocomplete.Input
          aria-label={STRINGS.chat.modelSearch.searchModels}
          placeholder={STRINGS.chat.modelSearch.searchModels}
          className="h-10 min-w-0 flex-1 bg-transparent outline-none touch:h-12 touch:text-[1rem]"
        />
        {(working || groups === null) && <Spinner />}
      </div>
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
            <Autocomplete.Group key={group.harness} items={group.items}>
              {group.harness !== '' && (
                <Autocomplete.GroupLabel className={POPUP_LABEL}>
                  {group.harness}
                </Autocomplete.GroupLabel>
              )}
              <Autocomplete.Collection>
                {(choice: ModelChoice) => (
                  <ModelRow
                    key={choice.id}
                    choice={choice}
                    current={sameModel(current, choice)}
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
            options={effort.options.map(({ value, name }) => ({ value, label: name }))}
            onChange={(value) => void effort.onChange(value)}
          />
        </div>
      )}
    </Autocomplete.Root>
  )
}
