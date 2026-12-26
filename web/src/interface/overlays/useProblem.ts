import { useCallback, useRef } from 'react'

import type { ShowMessage } from './Toast'

const nothing = () => {}

export function useProblem(show: ShowMessage): (problem: string | null) => void {
  const close = useRef(nothing)
  return useCallback(
    (problem) => {
      close.current()
      close.current = problem === null ? nothing : show(problem, 'error')
    },
    [show],
  )
}
