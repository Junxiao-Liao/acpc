import { useEffect, useState } from 'react'

import { STRINGS } from '../../strings'
import { type ModelGroup, type ModelSource, modelGroup } from './modelChoices'

const TYPING_PAUSE_MS = 120

type Found = { groups: readonly ModelGroup[]; guidance?: string }

export function useModelGroups(source: ModelSource, query: string) {
  const [found, setFound] = useState<Found | null>(null)
  const search = source.kind === 'search' ? source.search : null
  const harness = source.kind === 'search' ? source.harness : ''

  useEffect(() => {
    if (search === null) return
    let current = true
    const timer = window.setTimeout(
      () => {
        void search(query).then(
          ({ matches, guidance }) => {
            if (current)
              setFound({
                groups: matches.length === 0 ? [] : [modelGroup(harness, matches)],
                guidance,
              })
          },
          () => {
            if (current) setFound({ groups: [], guidance: STRINGS.errors.modelCatalogUnavailable })
          },
        )
      },
      query.trim() === '' ? 0 : TYPING_PAUSE_MS,
    )
    return () => {
      current = false
      window.clearTimeout(timer)
    }
  }, [search, harness, query])

  if (source.kind === 'known') return { groups: source.groups, guidance: undefined }
  return { groups: found?.groups ?? null, guidance: found?.guidance }
}
