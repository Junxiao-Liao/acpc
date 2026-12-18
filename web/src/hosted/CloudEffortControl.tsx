import { useEffect, useState } from 'react'

import { fetchChatTargets, setCloudEffort } from './api'

export function CloudEffortControl({ chatId, refreshKey }: { chatId: string; refreshKey?: unknown }) {
  const [options, setOptions] = useState<Array<{ value: string; name: string }>>([])
  const [current, setCurrent] = useState<string>('')
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    const controller = new AbortController()
    void fetchChatTargets(chatId, controller.signal).then(
      (value) => {
        if (controller.signal.aborted) return
        setOptions(value.effort_options ?? [])
        setCurrent(value.effort ?? value.current_effort ?? '')
      },
      () => {},
    )
    return () => controller.abort()
  }, [chatId, refreshKey])

  if (options.length === 0) return null
  return (
    <select
      className="quiet-button mode-select"
      aria-label="Reasoning effort"
      title="Applies from the next reply"
      value={options.some((option) => option.value === current) ? current : ''}
      disabled={busy}
      onChange={(event) => {
        const next = event.currentTarget.value
        if (next === '' || next === current) return
        setBusy(true)
        void setCloudEffort(chatId, next).then(
          () => {
            setBusy(false)
            setCurrent(next)
          },
          () => setBusy(false),
        )
      }}
    >
      {current === '' && <option value="" disabled>Effort: default</option>}
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          Effort: {option.name}
        </option>
      ))}
    </select>
  )
}
