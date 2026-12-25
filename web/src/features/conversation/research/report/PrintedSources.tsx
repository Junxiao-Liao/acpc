import { STRINGS } from '../../../../strings'
import { isCited, type Source } from '../sources'

export function PrintedSources({ sources }: { sources: readonly Source[] }) {
  const cited = sources.filter(isCited)
  if (cited.length === 0) return null
  return (
    <section className="report-printed markdown-body">
      <h2>{STRINGS.research.sourcesTab}</h2>
      <ol>
        {cited.map(({ address, number, title, url }) => (
          <li key={address} value={number}>
            {title}
            <br />
            {url}
          </li>
        ))}
      </ol>
    </section>
  )
}
