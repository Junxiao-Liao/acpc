import { useEffect, useState } from 'react'

import { fetchCloudTargets } from './api'
import type { TargetsResponse } from './types'

type Props = {
  idPrefix: string
  harness: string
  model: string
  disabled?: boolean
  onChange: (harness: string, model: string) => void
}

export function TargetCatalogFields({ idPrefix, harness, model, disabled = false, onChange }: Props) {
  const [targets, setTargets] = useState<TargetsResponse | null>(null)
  const [notice, setNotice] = useState('')

  useEffect(() => {
    const controller = new AbortController()
    void fetchCloudTargets(controller.signal).then(
      (value) => {
        if (!controller.signal.aborted) setTargets(value)
      },
      () => {
        if (!controller.signal.aborted) setNotice('Hosted target catalog unavailable.')
      },
    )
    return () => controller.abort()
  }, [])

  const selected = targets?.targets.find((target) => target.harness === harness)
  const harnessOptions = [...(targets?.targets.map((target) => target.harness) ?? [])]
  if (harness !== '' && !harnessOptions.includes(harness)) harnessOptions.push(harness)
  const modelOptions = [...(selected?.models ?? [])]
  if (model !== '' && !modelOptions.includes(model)) modelOptions.push(model)

  return (
    <>
      {notice !== '' && <p role="status" className="muted-block">{notice}</p>}
      <label htmlFor={`${idPrefix}-harness`}>Default harness (optional)</label>
      <select
        id={`${idPrefix}-harness`}
        value={harness}
        disabled={disabled || targets === null}
        onChange={(event) => {
          const nextHarness = event.currentTarget.value
          const next = targets?.targets.find((target) => target.harness === nextHarness)
          onChange(nextHarness, nextHarness === '' ? '' : next?.default_model ?? next?.models[0] ?? '')
        }}
      >
        <option value="">Host default</option>
        {harnessOptions.map((item) => (
          <option key={item} value={item}>{item}</option>
        ))}
      </select>
      <label htmlFor={`${idPrefix}-model`}>Default model (optional)</label>
      <select
        id={`${idPrefix}-model`}
        value={model}
        disabled={disabled || targets === null || harness === ''}
        onChange={(event) => onChange(harness, event.currentTarget.value)}
      >
        <option value="">Harness default</option>
        {modelOptions.map((item) => (
          <option key={item} value={item}>{item}</option>
        ))}
      </select>
      {harness !== '' && selected !== undefined && (
        <p className="muted-block">Catalog target: {selected.harness} · {selected.models.length} model{selected.models.length === 1 ? '' : 's'}</p>
      )}
    </>
  )
}
