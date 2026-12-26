import { useEffect, useMemo, useState } from 'react'
import { atTokenAtCursor } from './composerCompletionUtils'
import type { ComposerFileMatch, SearchFiles } from './composerTypes'

const ASK_AFTER_MS = 120
const ASK_AGAIN_AFTER_MS = 300

type FileCompletionParams = {
  draft: string
  cursor: number
  slashActive: boolean
  searchFiles?: SearchFiles
  setDraftAtCursor: (value: string, position: number) => void
}

export function useFileCompletions({
  draft,
  cursor,
  slashActive,
  searchFiles,
  setDraftAtCursor,
}: FileCompletionParams) {
  const [fileDismissed, setFileDismissed] = useState<{ start: number; query: string } | undefined>(
    undefined,
  )
  const [fileMatches, setFileMatches] = useState<readonly ComposerFileMatch[]>([])
  const [filesLoading, setFilesLoading] = useState(false)
  const [notAllSearched, setNotAllSearched] = useState(false)
  const atToken = useMemo(() => atTokenAtCursor(draft, cursor), [cursor, draft])
  const fileDismissedCurrent =
    atToken !== undefined &&
    fileDismissed?.start === atToken.start &&
    fileDismissed?.query === atToken.query
  const fileQueryActive =
    !slashActive && atToken !== undefined && searchFiles !== undefined && !fileDismissedCurrent

  const atStart = atToken?.start
  const atQuery = atToken?.query

  useEffect(() => {
    if (
      !fileQueryActive ||
      atStart === undefined ||
      atQuery === undefined ||
      searchFiles === undefined
    ) {
      setFileMatches([])
      setFilesLoading(false)
      return
    }
    let cancelled = false
    setFileMatches([])
    setFilesLoading(true)
    setNotAllSearched(false)
    let timer = 0
    const ask = () => {
      void searchFiles(atQuery)
        .then(({ files, scanning = false, truncated = false }) => {
          if (cancelled) return
          setFileMatches(files)
          setFilesLoading(scanning)
          setNotAllSearched(truncated && !scanning)
          if (scanning) timer = window.setTimeout(ask, ASK_AGAIN_AFTER_MS)
        })
        .catch(() => {
          if (!cancelled) setFilesLoading(false)
        })
    }
    timer = window.setTimeout(ask, ASK_AFTER_MS)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [atStart, atQuery, fileQueryActive, searchFiles])

  const acceptFile = (path: string) => {
    if (atToken === undefined) return
    const insertion = `@${path} `
    const suffix = draft.slice(atToken.end).replace(/^\s+/u, '')
    const value = `${draft.slice(0, atToken.start)}${insertion}${suffix}`
    const position = atToken.start + insertion.length
    setFileDismissed(undefined)
    setDraftAtCursor(value, position)
  }

  return {
    atToken,
    fileMatches,
    filesLoading,
    notAllSearched,
    fileQueryActive,
    acceptFile,
    dismissFile: () => {
      if (atToken !== undefined) setFileDismissed({ start: atToken.start, query: atToken.query })
    },
  }
}
