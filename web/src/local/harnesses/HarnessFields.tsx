import { useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { Switch } from '../../interface/fields/Switch'
import { TextArea } from '../../interface/fields/TextArea'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import { type DraftField, deriveHarnessId, type HarnessDraft, hasMoreOptions } from './harnessDraft'

const TEXT = STRINGS.harnesses.form

export type DraftProblem = { field: DraftField; text: string }

export function HarnessFields({
  draft,
  problem,
  moreShown = false,
  onChange,
}: {
  draft: HarnessDraft
  problem: DraftProblem | null
  moreShown?: boolean
  onChange: (change: Partial<HarnessDraft>) => void
}) {
  const [more, setMore] = useState(moreShown || hasMoreOptions(draft))
  const errorOf = (field: DraftField) => (problem?.field === field ? problem.text : undefined)
  return (
    <>
      <TextField
        label={TEXT.command}
        value={draft.commandLine}
        placeholder={TEXT.commandExample}
        spellCheck={false}
        autoComplete="off"
        error={errorOf('commandLine')}
        className="font-mono text-meta"
        onChange={(event) => onChange({ commandLine: event.currentTarget.value })}
      />
      <TextField
        label={TEXT.name}
        value={draft.name}
        placeholder={deriveHarnessId(draft.commandLine)}
        spellCheck={false}
        autoComplete="off"
        error={errorOf('name')}
        onChange={(event) => onChange({ name: event.currentTarget.value })}
      />
      {more ? (
        <>
          <TextField
            label={TEXT.loginCommand}
            value={draft.loginLine}
            placeholder={TEXT.loginCommandExample}
            spellCheck={false}
            autoComplete="off"
            className="font-mono text-meta"
            onChange={(event) => onChange({ loginLine: event.currentTarget.value })}
          />
          <TextArea
            label={TEXT.environment}
            rows={3}
            value={draft.environment}
            placeholder={TEXT.environmentExample}
            spellCheck={false}
            error={errorOf('environment')}
            className="font-mono text-meta"
            onChange={(event) => onChange({ environment: event.currentTarget.value })}
          />
          <Switch
            label={TEXT.subscription}
            checked={draft.subscription}
            onChange={(subscription) => onChange({ subscription })}
          />
        </>
      ) : (
        <Button
          variant="ghost"
          size="small"
          className="-ml-2.5 self-start"
          onClick={() => setMore(true)}
        >
          {TEXT.more}
        </Button>
      )}
    </>
  )
}
