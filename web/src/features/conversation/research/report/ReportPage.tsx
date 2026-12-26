import { ArrowLeft, TableOfContents } from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'

import { IconButton } from '../../../../interface/actions/IconButton'
import { classNames } from '../../../../interface/classNames'
import { Drawer } from '../../../../interface/overlays/Drawer'
import { FullPage } from '../../../../interface/overlays/FullPage'
import { STRINGS } from '../../../../strings'
import { PanelPage } from '../../../frame/SidePanel'
import { PHONE, useMediaQuery } from '../../../frame/useMediaQuery'
import { ReplyToSelection } from '../../../quotes/ReplyToSelection'
import type { Research, ResearchReport } from '../researchTypes'
import { SourcesList, sourceElementId } from '../SourcesList'
import { sourcesOf } from '../sources'
import { ReportArticle } from './ReportArticle'
import { ReportContents } from './ReportContents'
import { ReportTools } from './ReportTools'
import { readReport } from './reportText'
import { useDocumentTitle } from './useDocumentTitle'
import { useReadHeading } from './useReadHeading'

const TEXT = STRINGS.research

const ROOM_FOR_SOURCES = '(min-width: 1024px)'
const ROOM_FOR_CONTENTS = '(min-width: 1280px)'
const TITLE_HEIGHT = 72

type Sheet = 'contents' | 'sources'

type FinishedReport = { research: Research; report: ResearchReport; text: string }

function useShownSource(sheetOpen: boolean) {
  const [shown, setShown] = useState<{ number: number } | null>(null)
  useEffect(() => {
    if (shown === null) return
    const frame = window.requestAnimationFrame(() => {
      const element = document.getElementById(sourceElementId(shown.number))
      element?.scrollIntoView({ block: 'nearest' })
      if (!sheetOpen) element?.focus({ preventScroll: true })
    })
    return () => window.cancelAnimationFrame(frame)
  }, [shown, sheetOpen])
  return { number: shown?.number, show: useCallback((number: number) => setShown({ number }), []) }
}

export function ReportPage({
  research,
  report,
  text,
  onClose,
}: FinishedReport & { onClose: () => void }) {
  const phone = useMediaQuery(PHONE)
  const roomForSources = useMediaQuery(ROOM_FOR_SOURCES)
  const roomForContents = useMediaQuery(ROOM_FOR_CONTENTS)
  const [sheet, setSheet] = useState<Sheet | null>(null)
  const [titlePassed, setTitlePassed] = useState(false)
  const read = useMemo(() => readReport(text, report.citations), [text, report])
  const sources = useMemo(() => sourcesOf(research), [research])
  const { area, attach, current, follow, choose } = useReadHeading(read.headings)
  const shown = useShownSource(sheet === 'sources')
  useDocumentTitle(report.title)

  const { show } = shown
  const showSource = useCallback(
    (number: number) => {
      if (!roomForSources) setSheet('sources')
      show(number)
    },
    [roomForSources, show],
  )
  const reach = (element: HTMLElement | null | undefined, block: ScrollLogicalPosition) => {
    setSheet(null)
    element?.scrollIntoView({ block, behavior: 'smooth' })
    return element
  }
  const openHeading = (id: string) => {
    choose(id)
    reach(document.getElementById(id), 'start')
  }
  const showInText = (number: number) =>
    reach(area.current?.querySelector<HTMLElement>(`[data-source="${number}"]`), 'center')?.focus({
      preventScroll: true,
    })

  const contents = read.headings.length > 0 && (
    <ReportContents headings={read.headings} current={current} onChoose={openHeading} />
  )
  const sourceList = (
    <SourcesList sources={sources} found={shown.number} onShowInText={showInText} />
  )
  return (
    <FullPage label={report.title} onClose={onClose} className="report-page" focusAtFirst={area}>
      <header
        className={classNames(
          'window-bar report-tools flex h-13 shrink-0 items-center gap-1 border-b transition-colors md:[--bar-padding:0.75rem]',
          titlePassed ? 'border-border' : 'border-transparent',
        )}
      >
        <IconButton icon={ArrowLeft} label={TEXT.backToConversation} onClick={onClose} />
        <p
          aria-hidden="true"
          className={classNames(
            'min-w-0 flex-1 truncate px-1 font-medium transition-opacity',
            !titlePassed && 'opacity-0',
          )}
        >
          {report.title}
        </p>
        {contents !== false && !roomForContents && (
          <IconButton
            icon={TableOfContents}
            label={TEXT.contents}
            onClick={() => setSheet('contents')}
          />
        )}
        <ReportTools
          title={report.title}
          text={text}
          asMenu={phone}
          onSources={sources.length > 0 && !roomForSources ? () => setSheet('sources') : undefined}
        />
      </header>
      <div className="report-columns flex min-h-0 flex-1">
        {contents !== false && roomForContents && (
          <nav
            aria-label={TEXT.contents}
            className="report-tools w-68 shrink-0 overflow-y-auto px-3 pt-8 pb-10"
          >
            {contents}
          </nav>
        )}
        <div
          ref={attach}
          tabIndex={-1}
          className="report-text relative min-w-0 flex-1 overflow-y-auto outline-none px-5 pt-6 pb-24 md:px-8 md:pt-8"
          onScroll={(event) => {
            setTitlePassed(event.currentTarget.scrollTop > TITLE_HEIGHT)
            follow()
          }}
        >
          <ReportArticle
            research={research}
            report={report}
            text={read}
            sources={sources}
            onShowSource={showSource}
          />
          <ReplyToSelection area={area} onReply={onClose} />
        </div>
        {sources.length > 0 && roomForSources && (
          <aside
            aria-label={TEXT.sourcesTab}
            className="report-sources w-88 shrink-0 overflow-y-auto border-l border-border px-2 pt-6 pb-10"
          >
            <h2 className="px-3 pb-2 text-heading font-semibold">{TEXT.sourcesTab}</h2>
            {sourceList}
          </aside>
        )}
      </div>
      {sheet !== null && (
        <Drawer open side="right" label={TEXT[sheetLabel(sheet)]} onClose={() => setSheet(null)}>
          <PanelPage title={TEXT[sheetLabel(sheet)]} onClose={() => setSheet(null)}>
            <div className="p-1.5">{sheet === 'contents' ? contents : sourceList}</div>
          </PanelPage>
        </Drawer>
      )}
    </FullPage>
  )
}

const sheetLabel = (sheet: Sheet) => (sheet === 'contents' ? 'contents' : 'sourcesTab')
