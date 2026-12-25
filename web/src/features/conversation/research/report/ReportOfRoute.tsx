import { lazy, Suspense, useEffect } from 'react'

import { goTo, useRoute } from '../../../navigation/useRoute'
import type { Row } from '../../timeline/rows'
import { researchIn } from '../researchRows'

const ReportPage = lazy(() => import('./ReportPage'))

export function ReportOfRoute({ rows, loading }: { rows: readonly Row[]; loading: boolean }) {
  const route = useRoute()
  const asked = route.page === 'session' ? route.report : undefined
  const session = route.page === 'session' ? route.id : undefined
  const research = asked === undefined ? undefined : researchIn(rows, asked)
  const report = research?.report
  const text = research?.text
  const close = () => {
    if (session !== undefined) goTo({ page: 'session', id: session }, { replace: true })
  }
  const missing = asked !== undefined && !loading && (report === undefined || text === undefined)
  useEffect(() => {
    if (missing && session !== undefined) goTo({ page: 'session', id: session }, { replace: true })
  }, [missing, session])
  if (research === undefined || report === undefined || text === undefined) return null
  return (
    <Suspense fallback={null}>
      <ReportPage research={research} report={report} text={text} onClose={close} />
    </Suspense>
  )
}
