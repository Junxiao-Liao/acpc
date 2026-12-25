import { useEffect, useMemo, useState } from 'react'
import { atTokenAtCursor } from './composerCompletionUtils'
import type { ComposerFileMatch } from './composerTypes'

type FileCompletionParams = {
  draft: string
  cursor: number
  slashActive: boolean
  searchFiles?: (query: string) => Promise<ComposerFileMatch[]>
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
  const [fileMatches, setFileMatches] = useState<ComposerFileMatch[]>([])
  const [filesLoading, setFilesLoading] = useState(false)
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
    const timer = window.setTimeout(() => {
      void searchFiles(atQuery)
        .then((matches) => {
          if (cancelled) return
          setFileMatches(matches)
          setFilesLoading(false)
        })
        .catch(() => {
          if (cancelled) return
          setFileMatches([])
          setFilesLoading(false)
        })
    }, 120)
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
    visibleFileMatches: fileMatches.slice(0, 8),
    filesLoading,
    fileQueryActive,
    acceptFile,
    dismissFile: () => {
      if (atToken !== undefined) setFileDismissed({ start: atToken.start, query: atToken.query })
    },
  }
}
