import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import { HarnessModelsForm } from '../panels/HarnessModelsForm'
import { TierSetupForm } from '../panels/TierSetupForm'

export function TiersPanel({
  harnesses,
  view,
  onSaved,
}: {
  harnesses: Harness[]
  view: 'tiers' | 'models'
  onSaved: () => Promise<void>
}) {
  if (harnesses.length === 0)
    return <p className="text-text-secondary">{STRINGS.settings.tiers.addHarnessFirst}</p>
  return (
    <div className="earlier">
      {view === 'models' ? (
        <HarnessModelsForm harnesses={harnesses} onSaved={onSaved} />
      ) : (
        <TierSetupForm harnesses={harnesses} onSaved={onSaved} />
      )}
    </div>
  )
}
