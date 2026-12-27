import { Check, Plus, X } from 'lucide-react'
import { useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { SearchField } from '../../interface/fields/SearchField'
import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { ServerHarness } from './api'
import { freeRuleOf, isPattern, matcherOf, matchesOf } from './modelRules'

const TEXT = STRINGS.administration.models

function ChosenRules({
  rules,
  models,
  onRemove,
  onAdd,
}: {
  rules: readonly string[]
  models: readonly string[]
  onRemove: (rule: string) => void
  onAdd: (rule: string) => void
}) {
  const free = freeRuleOf(models)
  return (
    <>
      {rules.map((rule) => (
        <ListRow
          key={rule}
          title={rule}
          detail={isPattern(rule) ? TEXT.count(matchesOf(rule, models)) : undefined}
          onSelect={() => onRemove(rule)}
          trailing={<Icon icon={X} className="text-text-tertiary" />}
          hint={TEXT.removeRule(rule)}
        />
      ))}
      {free !== null && !rules.includes(free) && (
        <ListRow
          title={TEXT.onlyFree}
          detail={`${free} · ${TEXT.count(matchesOf(free, models))}`}
          leading={<Icon icon={Plus} className="text-accent" />}
          onSelect={() => onAdd(free)}
        />
      )}
      {rules.length === 0 && free === null && (
        <p className="px-2.5 py-6 text-center text-text-tertiary">{TEXT.nothingChosen}</p>
      )}
    </>
  )
}

function FoundModels({
  query,
  rules,
  models,
  onAdd,
  onRemove,
}: {
  query: string
  rules: readonly string[]
  models: readonly string[]
  onAdd: (rule: string) => void
  onRemove: (rule: string) => void
}) {
  const pattern = isPattern(query)
  const matches = pattern
    ? matcherOf(query)
    : (model: string) => model.toLowerCase().includes(query.toLowerCase())
  const found = models.filter(matches)
  const covered = rules.map(matcherOf)
  if (found.length === 0)
    return <p className="px-2.5 py-6 text-center text-text-tertiary">{TEXT.noModelFound}</p>
  return (
    <>
      {pattern && !rules.includes(query) && (
        <ListRow
          title={TEXT.addRule(query)}
          detail={TEXT.count(found.length)}
          leading={<Icon icon={Plus} className="text-accent" />}
          onSelect={() => onAdd(query)}
        />
      )}
      {found.map((model) => {
        const chosen = covered.some((covers) => covers(model))
        return (
          <ListRow
            key={model}
            title={model}
            onSelect={() => (rules.includes(model) ? onRemove(model) : !chosen && onAdd(model))}
            trailing={chosen && <Icon icon={Check} className="text-accent" />}
          />
        )
      })}
    </>
  )
}

export function ChooseModelsDialog({
  harness,
  working,
  onSave,
  onClose,
}: {
  harness: ServerHarness
  working: boolean
  onSave: (rules: string[]) => Promise<boolean>
  onClose: () => void
}) {
  const [limited, setLimited] = useState(harness.rules.length > 0)
  const [rules, setRules] = useState<readonly string[]>(harness.rules)
  const [query, setQuery] = useState('')
  const models = harness.models.map((model) => model.id)
  const add = (rule: string) => {
    setRules((chosen) => [...chosen, rule])
    if (isPattern(rule)) setQuery('')
  }
  const remove = (rule: string) => setRules((chosen) => chosen.filter((other) => other !== rule))
  const save = async () => {
    if (await onSave(limited ? [...rules] : [])) onClose()
  }
  const searched = query.trim()
  return (
    <Dialog
      open
      onClose={onClose}
      width="medium"
      title={TEXT.modelsOf(harness.name)}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button
            variant="primary"
            working={working}
            disabled={limited && rules.length === 0}
            onClick={() => void save()}
          >
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <SegmentedControl
        label={TEXT.whichModels}
        value={limited ? 'chosen' : 'all'}
        options={[
          { value: 'all', label: TEXT.allModels(models.length) },
          { value: 'chosen', label: TEXT.onlyChosen },
        ]}
        onChange={(choice) => setLimited(choice === 'chosen')}
      />
      {limited && (
        <>
          <div className="mt-3">
            <SearchField
              label={TEXT.searchOrRule}
              value={query}
              onChange={setQuery}
              autoCapitalize="none"
              spellCheck={false}
            />
          </div>
          <div className="-mx-2.5 mt-2 h-[min(22rem,45dvh)] overflow-y-auto">
            {searched === '' ? (
              <ChosenRules rules={rules} models={models} onRemove={remove} onAdd={add} />
            ) : (
              <FoundModels
                query={searched}
                rules={rules}
                models={models}
                onAdd={add}
                onRemove={remove}
              />
            )}
          </div>
        </>
      )}
    </Dialog>
  )
}
