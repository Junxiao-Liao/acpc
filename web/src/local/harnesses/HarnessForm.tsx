import type { ReactNode } from 'react'

import { Button } from '../../interface/actions/Button'
import { ErrorNotice } from '../../interface/feedback/ErrorNotice'
import { STRINGS } from '../../strings'
import type { LocalApi } from '../api'
import { HarnessFields } from './HarnessFields'
import type { HarnessDraft } from './harnessDraft'
import type { HarnessChanges } from './useHarnessChanges'
import { useHarnessForm } from './useHarnessForm'

const TEXT = STRINGS.harnesses.form

export function HarnessForm({
  api,
  first,
  earlierId,
  moreShown,
  confirm,
  intro,
  save,
  onSaved,
  onCancel,
}: {
  api: LocalApi | undefined
  first: HarnessDraft
  earlierId?: string
  moreShown?: boolean
  confirm: string
  intro?: ReactNode
  save: HarnessChanges['save']
  onSaved: () => void
  onCancel: () => void
}) {
  const form = useHarnessForm({ api, first, earlierId, save, onSaved })
  return (
    <form onSubmit={(event) => void form.submit(event)} className="flex flex-col gap-4 pb-2">
      {intro}
      <HarnessFields
        draft={form.draft}
        problem={form.problem}
        moreShown={moreShown}
        onChange={form.change}
      />
      {form.noAnswer !== null && <ErrorNotice title={TEXT.noAnswer} detail={form.noAnswer} />}
      <div className="flex justify-end gap-2 pt-1">
        <Button onClick={onCancel}>{STRINGS.common.actions.cancel}</Button>
        <Button type="submit" variant="primary" working={form.working}>
          {form.noAnswer === null ? confirm : TEXT.keepAnyway}
        </Button>
      </div>
    </form>
  )
}
