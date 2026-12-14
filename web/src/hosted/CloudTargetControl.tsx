import { useEffect, useState } from 'react'

import { fetchChatTargets, HostedError } from './api'
import type { TargetsResponse } from './types'

export function CloudTargetControl({
  chatId,
  idle,
  onSwitch,
}: {
  chatId: string
  idle: boolean
  onSwitch: (harness: string, model: string) => Promise<boolean>
}) {
  const [open, setOpen] = useState(false)
  const [targets, setTargets] = useState<TargetsResponse | null>(null)
  const [harness, setHarness] = useState('')
  const [model, setModel] = useState('')
  const [query, setQuery] = useState('')
  const [harnessQuery, setHarnessQuery] = useState('')
  const [confirming, setConfirming] = useState(false)
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState('')

  useEffect(() => {
    if (!open) return
    const controller = new AbortController()
    setNotice('')
    void fetchChatTargets(chatId, controller.signal).then(
      (value) => {
        if (controller.signal.aborted) return
        setTargets(value)
        setHarness(value.harness ?? value.targets[0]?.harness ?? '')
        setModel(value.model ?? value.targets[0]?.default_model ?? value.targets[0]?.models[0] ?? '')
      },
      (error: unknown) => {
        if (controller.signal.aborted) return
        setNotice(error instanceof HostedError && error.status === 404 ? 'Hosted targets are unavailable on this host.' : 'Could not load hosted targets.')
      },
    )
    return () => controller.abort()
  }, [chatId, open])

  const selected = targets?.targets.find((target) => target.harness === harness)
  const harnesses = (targets?.targets ?? []).filter((target) => target.harness.toLowerCase().includes(harnessQuery.trim().toLowerCase()))
  if (selected !== undefined && !harnesses.some((target) => target.harness === selected.harness)) harnesses.unshift(selected)
  const models = (selected?.models ?? []).filter((item) => item.toLowerCase().includes(query.trim().toLowerCase()))
  const changed = targets !== null && (harness !== targets.harness || model !== targets.model)

  return (
    <span className="target-control" data-menu-keep>
      <button type="button" className="quiet-button" onClick={() => setOpen((value) => !value)}>
        Model: {targets?.model ?? 'saved default'}
      </button>
      {open && (
        <section className="target-popover" aria-label="Saved chat target">
          {notice !== '' && <p role="status" className="muted-block">{notice}</p>}
          {targets !== null && (
            <>
              <p className="muted-block">
                Effective {targets.harness ?? 'default'} / {targets.model ?? 'default'} · {targets.source === 'chat' ? 'chat preference' : targets.source === 'project' ? 'project default' : 'host default'}
              </p>
              <label htmlFor="target-harness-search">Search harnesses</label>
              <input id="target-harness-search" value={harnessQuery} onChange={(event) => setHarnessQuery(event.currentTarget.value)} />
              <label htmlFor="target-harness">Harness</label>
              <select
                id="target-harness"
                value={harness}
                onChange={(event) => {
                  const nextHarness = event.currentTarget.value
                  const next = targets.targets.find((target) => target.harness === nextHarness)
                  setHarness(nextHarness)
                  setModel(next?.default_model ?? next?.models[0] ?? '')
                  setConfirming(false)
                }}
              >
                {harnesses.map((target) => (
                  <option key={target.harness} value={target.harness}>{target.harness}</option>
                ))}
              </select>
              <label htmlFor="target-model-search">Search models</label>
              <input id="target-model-search" value={query} onChange={(event) => setQuery(event.currentTarget.value)} />
              <div className="target-model-list" role="group" aria-label="Target models">
                {models.map((item) => (
                  <button
                    key={item}
                    type="button"
                    className="quiet-button"
                    aria-pressed={item === model}
                    onClick={() => {
                      setModel(item)
                      setConfirming(false)
                    }}
                  >
                    {item}
                  </button>
                ))}
              </div>
              {changed && <p className="muted-block">Pending selection: {harness || 'host default'} / {model || 'target default'} — not saved yet.</p>}
              {changed && !confirming && (
                <button type="button" disabled={!idle || busy || model === ''} onClick={() => setConfirming(true)}>
                  Review target switch
                </button>
              )}
              {changed && confirming && (
                <div className="inline-control">
                  <span className="muted-inline">Switching is lossy for harness-private state.</span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setBusy(true)
                      void onSwitch(harness, model).then((ok) => {
                        setBusy(false)
                        if (ok) {
                          void fetchChatTargets(chatId).then((fresh) => setTargets(fresh)).catch(() => {})
                          setConfirming(false)
                          setOpen(false)
                        } else {
                          setHarness(targets.harness ?? harness)
                          setModel(targets.model ?? model)
                          setConfirming(false)
                        }
                      })
                    }}
                  >
                    Confirm switch
                  </button>
                </div>
              )}
              {!idle && changed && <p className="muted-block">Wait for the current turn to finish before switching.</p>}
            </>
          )}
        </section>
      )}
    </span>
  )
}
