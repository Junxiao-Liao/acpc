import { useRef, useState } from 'react'
import type { FormEvent } from 'react'

import type { ResearchDepth, ResearchEvidence } from './types'
import { useSheetDismiss } from '../features/useSheetDismiss'

type Props = {
  evidence: ResearchEvidence[]
  busy: boolean
  onRun: (topic: string, depth: ResearchDepth) => Promise<boolean>
  onClose: () => void
}

export function ResearchPanel({ evidence, busy, onRun, onClose }: Props) {
  const closeRef = useRef<HTMLButtonElement>(null)
  useSheetDismiss(onClose, closeRef)
  const [depth, setDepth] = useState<ResearchDepth>('standard')
  const [topic, setTopic] = useState('')

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (topic.trim() === '' || busy) return
    if (await onRun(topic.trim(), depth)) setTopic('')
  }

  return (
    <section className="create-panel" aria-label="Research run">
      <div className="panel-header-row">
        <strong>/research run</strong>
        <button ref={closeRef} type="button" className="quiet-button" onClick={onClose}>
          Close
        </button>
      </div>
      <form className="create-form" onSubmit={(event) => void submit(event)}>
        <label htmlFor="research-depth">Depth</label>
        <select
          id="research-depth"
          value={depth}
          onChange={(event) => setDepth(event.currentTarget.value as ResearchDepth)}
        >
          <option value="quick">Quick</option>
          <option value="standard">Standard</option>
          <option value="deep">Deep</option>
        </select>
        <label htmlFor="research-topic">Topic</label>
        <input
          id="research-topic"
          type="text"
          value={topic}
          maxLength={600}
          placeholder="What should the harness investigate?"
          onChange={(event) => setTopic(event.currentTarget.value)}
          required
        />
        <button type="submit" disabled={busy || topic.trim() === ''}>
          Run research
        </button>
      </form>
      {evidence.length > 0 && (
        <div className="evidence-list">
          <h4>Retained evidence</h4>
          <ul>
            {evidence.map((item) => (
              <li key={item.id}>
                <strong>[{item.depth}]</strong> {item.topic}
                {item.summary !== '' && <p className="muted-block">{item.summary}</p>}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  )
}
