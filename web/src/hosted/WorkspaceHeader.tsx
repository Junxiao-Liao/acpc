import type { FormEvent } from 'react'
import { STRINGS } from '../strings'
import { TargetCatalogFields } from './controls/TargetCatalogFields'
import type { AttentionItem } from './types'

type WorkspaceHeaderProps = {
  projectPanelOpen: boolean
  projectHarness: string
  projectModel: string
  setProjectHarness: (value: string) => void
  setProjectModel: (value: string) => void
  pending: boolean
  submitProject: (event: FormEvent<HTMLFormElement>) => Promise<void>
  catalogNotice: string | null
  attentionChooserOpen: boolean
  setAttentionChooserOpen: (open: boolean) => void
  attentionItems: AttentionItem[]
  attentionLabel: (item: AttentionItem) => string
  openAttention: (decisionId?: string) => Promise<void>
}

export function WorkspaceHeader({
  projectPanelOpen,
  projectHarness,
  projectModel,
  setProjectHarness,
  setProjectModel,
  pending,
  submitProject,
  catalogNotice,
  attentionChooserOpen,
  setAttentionChooserOpen,
  attentionItems,
  attentionLabel,
  openAttention,
}: WorkspaceHeaderProps) {
  return (
    <>
      {projectPanelOpen && (
        <section className="create-panel" aria-label={STRINGS.works.hostedWorkspace.newProject}>
          <form onSubmit={submitProject} className="create-form">
            <label htmlFor="project-title">{STRINGS.works.hostedWorkspace.projectTitle}</label>
            <input id="project-title" name="title" type="text" maxLength={200} required />
            <label htmlFor="project-instructions">
              {STRINGS.works.hostedWorkspace.instructions}
            </label>
            <textarea id="project-instructions" name="instructions" rows={3} maxLength={3000} />
            <TargetCatalogFields
              idPrefix="project-default"
              harness={projectHarness}
              model={projectModel}
              disabled={pending}
              onChange={(harness, model) => {
                setProjectHarness(harness)
                setProjectModel(model)
              }}
            />
            <button type="submit" disabled={pending}>
              {STRINGS.works.hostedWorkspace.createProject}
            </button>
          </form>
        </section>
      )}
      {catalogNotice !== null && (
        <p role="status" className="catalog-notice">
          {catalogNotice}
        </p>
      )}
      {attentionChooserOpen && attentionItems.length > 1 && (
        <section
          className="attention-chooser"
          aria-label={STRINGS.works.hostedWorkspace.pendingRequests}
        >
          <div className="panel-header-row">
            <strong>{STRINGS.works.hostedWorkspace.chooseRequest}</strong>
            <button
              type="button"
              className="quiet-button"
              onClick={() => setAttentionChooserOpen(false)}
            >
              {STRINGS.common.actions.close}
            </button>
          </div>
          {attentionItems.map((item) => (
            <button
              type="button"
              key={item.decision_id}
              className="attention-choice"
              onClick={() => void openAttention(item.decision_id)}
            >
              {attentionLabel(item)}
            </button>
          ))}
        </section>
      )}
    </>
  )
}
