import { useHosted } from './store'

export function whileSignedIn(): { signal: AbortSignal; release: () => void } {
  const name = useHosted.getState().identity?.name
  const controller = new AbortController()
  const release = useHosted.subscribe(({ identity }) => {
    if (identity?.name !== name) controller.abort()
  })
  return { signal: controller.signal, release }
}
