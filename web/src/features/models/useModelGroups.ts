import { useEffect, useMemo, useState } from 'react'

import { STRINGS } from '../../strings'
import { type ModelGroup, type ModelSource, matchingGroups, modelGroup } from './modelChoices'

const TYPING_PAUSE_MS = 120

type Found = { query: string; groups: readonly ModelGroup[]; guidance?: string }

export function useModelGroups(source: ModelSource, typed: string) {
  const query = typed.trim()
  const [everything, setEverything] = useState<Found | null>(null)
  const [found, setFound] = useState<Found | null>(null)
  const search = source.kind === 'search' ? source.search : null
  const harness = source.kind === 'search' ? source.harness : ''
  const asked = search !== null && (query !== '' || everything === null)

  useEffect(() => {
    if (!asked || search === null) return
    let current = true
    const show = (result: Omit<Found, 'query'>) => {
      if (current) (query === '' ? setEverything : setFound)({ query, ...result })
    }
    const timer = window.setTimeout(
      () => {
        void search(query).then(
          ({ matches, guidance }) =>
            show({ groups: matches.length === 0 ? [] : [modelGroup(harness, matches)], guidance }),
          () => show({ groups: [], guidance: STRINGS.errors.modelCatalogUnavailable }),
        )
      },
      query === '' ? 0 : TYPING_PAUSE_MS,
    )
    return () => {
      current = false
      window.clearTimeout(timer)
    }
  }, [asked, search, harness, query])

  const answer = query === '' ? everything : found?.query === query ? found : null
  const known = source.kind === 'known' ? source.groups : (everything?.groups ?? null)
  const matching = useMemo(
    () => (known === null ? null : matchingGroups(known, query)),
    [known, query],
  )
  if (source.kind === 'known') return { groups: matching, working: known === null }
  return {
    groups: answer?.groups ?? matching,
    guidance: answer?.guidance,
    working: answer === null,
  }
}
