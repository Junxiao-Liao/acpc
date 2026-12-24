import { useEffect, useState } from 'react'

import { fetchChatTargets, HostedError } from '../catalog/api'
import type { TargetsResponse } from '../types'
import { STRINGS } from '../../strings'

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
        setNotice(error instanceof HostedError && error.status === 404 ? STRINGS.errors.hosted.hostedTargetsUnavailable : STRINGS.errors.hosted.hostedTargetsLoadFailed)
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
        {STRINGS.settings.targets.triggerLabel(targets?.model)}
      </button>
      {open && (
        <section className="target-popover" aria-label={STRINGS.settings.targets.savedChatTarget}>
          {notice !== '' && <p role="status" className="muted-block">{notice}</p>}
          {targets !== null && (
            <>
              <p className="muted-block">
                {STRINGS.settings.targets.effectiveTarget(targets.harness, targets.model, targets.source === 'chat' ? STRINGS.settings.targets.chatPreference : targets.source === 'project' ? STRINGS.settings.targets.projectDefault : STRINGS.settings.targets.hostDefault)}
              </p>
              <label htmlFor="target-harness-search">{STRINGS.settings.targets.searchHarnesses}</label>
              <input id="target-harness-search" value={harnessQuery} onChange={(event) => setHarnessQuery(event.currentTarget.value)} />
              <label htmlFor="target-harness">{STRINGS.settings.targets.harness}</label>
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
              <label htmlFor="target-model-search">{STRINGS.settings.targets.searchModels}</label>
              <input id="target-model-search" value={query} onChange={(event) => setQuery(event.currentTarget.value)} />
              <div className="target-model-list" role="group" aria-label={STRINGS.settings.targets.targetModels}>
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
              {changed && <p className="muted-block">{STRINGS.settings.targets.pendingTargetSelection(harness, model)}</p>}
              {changed && !confirming && (
                <button type="button" disabled={!idle || busy || model === ''} onClick={() => setConfirming(true)}>
                  {STRINGS.settings.targets.reviewTargetSwitch}
                </button>
              )}
              {changed && confirming && (
                <div className="inline-control">
                  <span className="muted-inline">{STRINGS.settings.targets.switchingLossy}</span>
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
                    {STRINGS.settings.targets.confirmSwitch}
                  </button>
                </div>
              )}
              {!idle && changed && <p className="muted-block">{STRINGS.settings.targets.waitForTurn}</p>}
            </>
          )}
        </section>
      )}
    </span>
  )
}
