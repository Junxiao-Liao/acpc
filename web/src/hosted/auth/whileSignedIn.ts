import { useHosted } from './store'

export function whileSignedIn(): { signal: AbortSignal; release: () => void } {
  const email = useHosted.getState().identity?.email
  const controller = new AbortController()
  const release = useHosted.subscribe(({ identity }) => {
    if (identity?.email !== email) controller.abort()
  })
  return { signal: controller.signal, release }
}
