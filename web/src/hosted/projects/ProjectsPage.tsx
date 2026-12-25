import { Folder, Plus } from 'lucide-react'
import { useState } from 'react'

import { shownTime } from '../../features/frame/conversationEntry'
import { Page } from '../../features/frame/Page'
import { routeAddress } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { Button } from '../../interface/actions/Button'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { LoadProblem, type LoadProblemProps } from '../../interface/feedback/LoadProblem'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { STRINGS } from '../../strings'
import type { Project } from '../types'
import { NewProjectDialog } from './NewProjectDialog'

const GRID = 'grid gap-3 sm:grid-cols-2 xl:grid-cols-3'
const CARD = 'flex min-h-34 flex-col rounded-card border border-border bg-surface p-4'

function ProjectCard({ project }: { project: Project }) {
  return (
    <li>
      <a
        href={routeAddress({ page: 'project', id: project.id })}
        className={`${CARD} h-full transition-colors hover:border-border-strong hover:bg-surface-hover`}
      >
        <span className="line-clamp-2 text-conversation leading-6 font-medium">
          {project.title}
        </span>
        <span className="mt-1 flex-1">
          <span className="line-clamp-2 text-text-secondary">{project.instructions}</span>
        </span>
        <span className="mt-3 text-note text-text-tertiary">
          {shownTime(project.created_at_ms, Date.now())}
        </span>
      </a>
    </li>
  )
}

export default function ProjectsPage({
  projects,
  problem,
  more,
  onCreated,
}: {
  projects: readonly Project[] | null
  problem?: LoadProblemProps
  more?: () => void
  onCreated: () => void
}) {
  const [creating, setCreating] = useState(false)
  const createButton = (
    <Button variant="primary" icon={Plus} onClick={() => setCreating(true)}>
      {STRINGS.projects.create}
    </Button>
  )
  return (
    <>
      <Page title={STRINGS.frame.projects} actions={projects?.length === 0 ? null : createButton}>
        {projects === null && problem !== undefined && <LoadProblem {...problem} />}
        {projects === null && problem === undefined && (
          <div className={GRID}>
            {[1, 2, 3].map((key) => (
              <Skeleton key={key} className="h-34 rounded-card" />
            ))}
          </div>
        )}
        {projects?.length === 0 && (
          <EmptyState
            icon={Folder}
            title={STRINGS.projects.empty}
            text={STRINGS.projects.emptyText}
            action={createButton}
          />
        )}
        {projects !== null && projects.length > 0 && (
          <ul className={GRID}>
            {projects.map((project) => (
              <ProjectCard key={project.id} project={project} />
            ))}
          </ul>
        )}
        {more !== undefined && (
          <Button variant="ghost" className="mx-auto mt-5 flex" onClick={more}>
            {STRINGS.projects.older}
          </Button>
        )}
      </Page>
      {creating && (
        <NewProjectDialog
          onClose={() => setCreating(false)}
          onCreated={(project) => {
            onCreated()
            goTo({ page: 'project', id: project.id })
          }}
        />
      )}
    </>
  )
}
