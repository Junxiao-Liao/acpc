import { useState } from 'react'
import type { FormEvent } from 'react'

import type { FusionProfile, Harness, LocalSettings, TierMode } from './api'
import { requireSuccess } from './api'

type Props = {
  harnesses: Harness[]
  settings: LocalSettings
  profiles: FusionProfile[]
  onSaved: () => Promise<void>
  onClose: () => void
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim()
  return trimmed === '' ? null : trimmed
}

export function FusionPanel({ harnesses, settings, profiles, onSaved, onClose }: Props) {
  const api = window.acpcLocal
  const fallback = harnesses[0]?.id ?? ''
  const [tierMode, setTierMode] = useState<TierMode>(settings.tier_mode)
  const [leadHarness, setLeadHarness] = useState(settings.lead_harness ?? fallback)
  const [leadModel, setLeadModel] = useState(settings.lead_model ?? '')
  const [middleHarness, setMiddleHarness] = useState(settings.middle_harness ?? fallback)
  const [middleModel, setMiddleModel] = useState(settings.middle_model ?? '')
  const [workerHarness, setWorkerHarness] = useState(settings.worker_harness ?? fallback)
  const [workerModel, setWorkerModel] = useState(settings.worker_model ?? '')
  const [allowWorkers, setAllowWorkers] = useState(settings.allow_automated_workers)
  const [profileName, setProfileName] = useState('')
  const [status, setStatus] = useState('')
  const [busy, setBusy] = useState(false)

  const consumerFlagged = harnesses
    .filter(
      (h) =>
        h.consumer_subscription &&
        ((tierMode === 'three_tier' && h.id === middleHarness) ||
          (tierMode !== 'solo' && h.id === workerHarness)),
    )
    .map((h) => h.id)

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    if (tierMode !== 'solo' && !allowWorkers) {
      setStatus('Authorize automated downstream workers before enabling 2-tier or 3-tier Fusion.')
      return
    }
    setBusy(true)
    try {
      const next: LocalSettings = {
        ...settings,
        tier_mode: tierMode,
        lead_harness: emptyToNull(leadHarness),
        lead_model: emptyToNull(leadModel),
        middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
        middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
        worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
        worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        allow_automated_workers: allowWorkers,
      }
      requireSuccess(await api.saveSettings(next))
      await onSaved()
      setStatus('Saved Fusion settings to shared Turso DB.')
    } catch {
      setStatus('Could not save Fusion settings.')
    } finally {
      setBusy(false)
    }
  }

  const saveAsProfile = async () => {
    if (api === undefined || busy || profileName.trim() === '' || leadHarness === '') return
    setBusy(true)
    try {
      const name = profileName.trim()
      requireSuccess(
        await api.saveProfile(name, {
          name,
          tier_mode: tierMode,
          lead_harness: leadHarness,
          lead_model: emptyToNull(leadModel),
          middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
          middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
          worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
          worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        }),
      )
      setProfileName('')
      await onSaved()
      setStatus(`Saved profile "${name}".`)
    } catch {
      setStatus('Could not save profile.')
    } finally {
      setBusy(false)
    }
  }

  const loadProfile = (profile: FusionProfile) => {
    setTierMode(profile.tier_mode)
    setLeadHarness(profile.lead_harness)
    setLeadModel(profile.lead_model ?? '')
    if (profile.middle_harness) setMiddleHarness(profile.middle_harness)
    setMiddleModel(profile.middle_model ?? '')
    if (profile.worker_harness) setWorkerHarness(profile.worker_harness)
    setWorkerModel(profile.worker_model ?? '')
    setStatus(`Loaded profile "${profile.name}". Click Save defaults to apply.`)
  }

  const deleteProfile = async (name: string) => {
    if (api === undefined || busy) return
    setBusy(true)
    try {
      requireSuccess(await api.deleteProfile(name))
      await onSaved()
      setStatus(`Removed profile "${name}".`)
    } catch {
      setStatus('Could not delete profile.')
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="create-panel" aria-label="Fusion and Model Configuration">
      <div className="panel-header-row">
        <strong>Fusion &amp; Model Configuration</strong>
        <button type="button" className="quiet-button" onClick={onClose}>
          Close
        </button>
      </div>
      {harnesses.length === 0 ? (
        <p className="muted-block">Configure at least one local harness first.</p>
      ) : (
        <form className="create-form" onSubmit={(event) => void save(event)}>
          <div className="secret-tools" role="group" aria-label="Tier mode">
            {(['solo', 'two_tier', 'three_tier'] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                className={tierMode === mode ? undefined : 'quiet-button'}
                onClick={() => setTierMode(mode)}
              >
                {mode === 'solo' ? '1-tier Solo' : mode === 'two_tier' ? '2-tier Fusion' : '3-tier Fusion'}
              </button>
            ))}
          </div>
          <label htmlFor="fusion-lead">Lead harness</label>
          <select id="fusion-lead" value={leadHarness} onChange={(e) => setLeadHarness(e.currentTarget.value)}>
            {harnesses.map((h) => (
              <option key={h.id} value={h.id}>{h.id}</option>
            ))}
          </select>
          <label htmlFor="fusion-lead-model">Lead model (optional)</label>
          <input id="fusion-lead-model" value={leadModel} placeholder="harness default" onChange={(e) => setLeadModel(e.currentTarget.value)} />

          {tierMode === 'three_tier' && (
            <>
              <label htmlFor="fusion-middle">Middle harness</label>
              <select id="fusion-middle" value={middleHarness} onChange={(e) => setMiddleHarness(e.currentTarget.value)}>
                {harnesses.map((h) => (
                  <option key={h.id} value={h.id}>{h.id}</option>
                ))}
              </select>
              <label htmlFor="fusion-middle-model">Middle model (optional)</label>
              <input id="fusion-middle-model" value={middleModel} placeholder="harness default" onChange={(e) => setMiddleModel(e.currentTarget.value)} />
            </>
          )}

          {tierMode !== 'solo' && (
            <>
              <label htmlFor="fusion-worker">Worker harness</label>
              <select id="fusion-worker" value={workerHarness} onChange={(e) => setWorkerHarness(e.currentTarget.value)}>
                {harnesses.map((h) => (
                  <option key={h.id} value={h.id}>{h.id}</option>
                ))}
              </select>
              <label htmlFor="fusion-worker-model">Worker model (optional)</label>
              <input id="fusion-worker-model" value={workerModel} placeholder="harness default" onChange={(e) => setWorkerModel(e.currentTarget.value)} />
              <label>
                <input type="checkbox" checked={allowWorkers} onChange={(e) => setAllowWorkers(e.currentTarget.checked)} /> Authorize automated downstream workers
              </label>
              {consumerFlagged.length > 0 && (
                <p className="catalog-notice" role="status">
                  Warning: [{consumerFlagged.join(', ')}] marked consumer_subscription; verify provider Terms of Service before automated delegation.
                </p>
              )}
            </>
          )}

          <button type="submit" disabled={busy}>
            Save Fusion defaults
          </button>

          <div className="panel-header-row">
            <input
              aria-label="Profile name"
              value={profileName}
              placeholder="Save preset as..."
              onChange={(e) => setProfileName(e.currentTarget.value)}
            />
            <button type="button" className="quiet-button" disabled={busy || profileName.trim() === ''} onClick={() => void saveAsProfile()}>
              Save profile
            </button>
          </div>
          {profiles.length > 0 && (
            <ul className="nav-list">
              {profiles.map((prof) => (
                <li key={prof.name} className="panel-header-row">
                  <button type="button" className="quiet-button" onClick={() => loadProfile(prof)}>
                    {prof.name} ({prof.tier_mode === 'solo' ? '1-tier' : prof.tier_mode === 'two_tier' ? '2-tier' : '3-tier'})
                  </button>
                  <button type="button" className="quiet-button" disabled={busy} onClick={() => void deleteProfile(prof.name)}>
                    Delete
                  </button>
                </li>
              ))}
            </ul>
          )}
        </form>
      )}
      {status !== '' && <p role="status" className="muted-block">{status}</p>}
    </section>
  )
}
