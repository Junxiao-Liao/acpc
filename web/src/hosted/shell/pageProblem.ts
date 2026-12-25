import type { Route } from '../../features/navigation/routes'
import type { LoadProblemProps } from '../../interface/feedback/LoadProblem'
import type { WorkspaceShell } from './useWorkspaceShell'

export function pageProblem(
  { page }: Route,
  { problems, routed }: Pick<WorkspaceShell, 'problems' | 'routed'>,
): LoadProblemProps | undefined {
  if (page === 'projects' || page === 'project') return problems.projects
  if (page === 'sessions') return problems.sessions
  return page === 'session' && routed.state === 'loading' ? problems.sessions : undefined
}
