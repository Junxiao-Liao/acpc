import { Tabs } from '../../../src/interface/layout/Tabs'
import { ActionSamples } from './ActionSamples'
import { FeedbackSamples } from './FeedbackSamples'
import { FieldSamples } from './FieldSamples'
import { OverlaySamples } from './OverlaySamples'
import { Sample } from './Sample'

export function ComponentsPage() {
  return (
    <main className="h-full overflow-y-auto">
      <div className="mx-auto max-w-5xl px-4 py-6">
        <h1 className="text-greeting font-medium">Components</h1>
        <div className="grid gap-x-10 md:grid-cols-2">
          <div className="min-w-0">
            <ActionSamples />
            <OverlaySamples />
            <Sample title="Tabs">
              <Tabs
                label="Research"
                tabs={[
                  { value: 'activity', label: 'Activity', content: <p className="p-4">Steps</p> },
                  { value: 'sources', label: 'Sources', content: <p className="p-4">Sites</p> },
                ]}
              />
            </Sample>
          </div>
          <div className="min-w-0">
            <FieldSamples />
            <FeedbackSamples />
          </div>
        </div>
      </div>
    </main>
  )
}
