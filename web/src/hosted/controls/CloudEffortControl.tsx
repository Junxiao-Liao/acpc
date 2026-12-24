import { useEffect, useState } from 'react'

import { fetchChatTargets, setCloudEffort } from '../catalog/api'
import { STRINGS } from '../../strings'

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
      aria-label={STRINGS.settings.effort.reasoningEffort}
      title={STRINGS.settings.effort.appliesNextReply}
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
      {current === '' && <option value="" disabled>{STRINGS.settings.effort.defaultLabel}</option>}
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {STRINGS.settings.effort.label(option.name)}
        </option>
      ))}
    </select>
  )
}
