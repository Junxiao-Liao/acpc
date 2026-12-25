import { STRINGS } from '../../strings'
import { Button } from '../actions/Button'
import { EmptyState } from './EmptyState'

export type LoadProblemProps = { text: string; retry: () => void }

export function LoadProblem({ text, retry }: LoadProblemProps) {
  return (
    <EmptyState
      title={text}
      action={<Button onClick={retry}>{STRINGS.common.actions.retry}</Button>}
    />
  )
}
