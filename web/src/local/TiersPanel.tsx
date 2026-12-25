import { STRINGS } from '../strings'
import type { Harness } from './api'
import { HarnessModelsForm } from './panels/HarnessModelsForm'
import { TierSetupForm } from './panels/TierSetupForm'

type TiersPanelProps = {
  harnesses: Harness[]
  view: 'tiers' | 'models'
  onSaved: () => Promise<void>
  onClose: () => void
}

export function TiersPanel({ harnesses, view, onSaved, onClose }: TiersPanelProps) {
  return (
    <section className="create-panel" aria-label={STRINGS.settings.tiers.panel[view]}>
      <div className="panel-header-row">
        <strong>{STRINGS.settings.tiers.panel[view]}</strong>
        <button type="button" className="quiet-button" onClick={onClose}>
          {STRINGS.common.actions.close}
        </button>
      </div>
      {harnesses.length === 0 && (
        <p className="muted-block">{STRINGS.settings.tiers.addHarnessFirst}</p>
      )}
      {harnesses.length > 0 && view === 'models' && (
        <HarnessModelsForm harnesses={harnesses} onSaved={onSaved} />
      )}
      {harnesses.length > 0 && view === 'tiers' && (
        <TierSetupForm harnesses={harnesses} onSaved={onSaved} />
      )}
    </section>
  )
}
