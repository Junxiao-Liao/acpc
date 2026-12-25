export const REPORT_TITLE = 'Streets closed in front of schools: what cities measured'

type Page = { url: string; title: string }
type Saved = Page & { excerpt: string; unseen?: boolean }

const PAGES = {
  council: {
    url: 'https://www.city-council.example/transport/school-streets/evaluation-2025',
    title: 'School streets: evaluation of the first 48 schools',
  },
  university: {
    url: 'https://research.northfield-university.example/papers/school-street-injuries.pdf',
    title: 'Injuries near schools before and after traffic closures',
  },
  health: {
    url: 'https://health-office.example/air/school-entrances',
    title: 'Air quality at school entrances, 2023 to 2025',
  },
  paper: {
    url: 'https://www.daily-courier.example/2025/03/parents-school-streets',
    title: 'Parents welcome car-free school run, shops are divided',
  },
  statistics: {
    url: 'https://road-statistics.example/road/casualties/children',
    title: 'Children hurt in road traffic by age and time of day',
  },
  handbook: {
    url: 'https://street-handbook.example/handbook/closing-times',
    title: 'Handbook for school streets: closing times and signs',
  },
  forum: {
    url: 'https://forum.parents.example/t/school-street-experience/4182',
    title: 'Our school street after one year',
  },
} satisfies Record<string, Page>

export const PASSAGES: Saved[] = [
  {
    ...PAGES.council,
    excerpt:
      'Across the 48 schools, motor traffic in the closed streets fell by 71 per cent during closing times. Traffic in the neighbouring streets rose by 5 per cent, which is within the usual variation of the counts.',
  },
  {
    ...PAGES.council,
    excerpt:
      'The share of children who came by car went down from 24 to 17 per cent in the first year.',
  },
  {
    ...PAGES.university,
    excerpt:
      'We observed 11 injuries in the 36 months before and 4 in the 36 months after the closures. Given the small numbers, the change is not statistically significant (p = 0.09).',
  },
  {
    ...PAGES.health,
    excerpt:
      'Mean nitrogen dioxide at the entrances was 23 per cent lower during closing times than at comparable schools without a closure. Over the whole day the difference was 4 per cent.',
  },
  {
    ...PAGES.paper,
    excerpt:
      'Of the 1,200 parents who answered, 78 per cent want the closure to stay. Among 64 shop owners in the area, 29 reported fewer customers in the morning.',
  },
  {
    ...PAGES.statistics,
    excerpt:
      'One in five children who were hurt on the way to or from school was hurt within 100 metres of the entrance.',
  },
  {
    ...PAGES.handbook,
    excerpt:
      'Most schools close the street for 30 to 45 minutes in the morning and again in the afternoon. A folding sign and two volunteers are enough where the street has one entry.',
  },
  {
    ...PAGES.forum,
    excerpt: 'After the first winter we had trouble finding volunteers for the barrier.',
    unseen: true,
  },
]

export const QUESTIONS = [
  'How much did motor traffic change in the closed streets and around them?',
  'Were fewer children hurt?',
  'Did the air at the entrances get better?',
  'What do parents and shop owners say?',
  'What does a closure need every day?',
]

export const CITATIONS = [
  { source: 1, passage: 'p1', state: 'supported' },
  { source: 2, passage: 'p3', state: 'supported' },
  { source: 3, passage: 'p4', state: 'supported' },
  { source: 1, passage: 'p1', state: 'supported' },
  { source: 1, passage: 'p2', state: 'supported' },
  { source: 2, passage: 'p3', state: 'supported' },
  { source: 4, passage: 'p6', state: 'not_checked' },
  { source: 3, passage: 'p4', state: 'supported' },
  {
    source: 5,
    passage: 'p5',
    state: 'not_supported',
    reason: 'The passage counts 29 of 64 shops, not most of them.',
  },
  { source: 6, passage: 'p7', state: 'supported' },
]

const link = (number: number, { title, url }: Page) => `${String(number)}. [${title}](${url})`

export const REPORT = `# ${REPORT_TITLE}

Closing the street in front of a school at the start and end of the day removes most of the motor traffic there [1]. The number of injured children went down as well, but the numbers are too small to prove an effect [2]. The air at the entrance is clearly better while the street is closed [3].

## Traffic

Traffic in the closed streets fell by 71 per cent during closing times, and the neighbouring streets did not get noticeably busier [1]. Fewer children came by car:

| Way to school | Before | After one year |
| --- | ---: | ---: |
| By car | 24 % | 17 % |
| On foot, by bicycle or bus | 76 % | 83 % |

The share of car trips comes from the same evaluation [1].

## Injuries

The only study with a comparison before and after counted 11 injuries in three years before the closures and 4 in three years after them. Its authors call the change not significant [2]. One in five injuries on the way to school happens within 100 metres of the entrance [4?], so a closure can only reach a part of them.

### What is not known

No source separates the effect of the closure from lower speed limits that came at the same time.

## Air

Nitrogen dioxide was 23 per cent lower during closing times than at comparable schools. Over the whole day the difference was only 4 per cent [3].

## Parents and shops

Most parents want the closure to stay, while most shop owners report fewer customers in the morning [5!].

## Running a school street

1. Close the street for 30 to 45 minutes in the morning and in the afternoon.
2. Put a folding sign at every entry.
3. Plan two volunteers for each entry [6].

## Sources

${[PAGES.council, PAGES.university, PAGES.health, PAGES.statistics, PAGES.paper, PAGES.handbook]
  .map((page, index) => link(index + 1, page))
  .join('\n')}

*? not checked against its source · ! not supported by its source*
`

const firstLine = `# ${REPORT_TITLE}\n`

export const UNCHECKED_CITATIONS = CITATIONS.map(({ source, passage }) => ({
  source,
  passage,
  state: 'not_checked',
}))

export const UNCHECKED_REPORT = REPORT.replace(
  firstLine,
  `${firstLine}\n*No citation was checked.*\n`,
)
  .replace(/\[(\d+)[?!]\]/g, '[$1]')
  .replace(/\n\*\? .*\n$/, '')

export const UNCITED_REPORT = REPORT.slice(0, REPORT.indexOf('\n## Sources'))
  .replace(firstLine, `${firstLine}\n*This report cites no source.*\n`)
  .replace(/ \[\d+[?!]?\]/g, '')

export const VISITED = [
  { kind: 'search', text: 'school streets traffic closure evaluation' },
  { kind: 'page', text: PAGES.council.url },
  { kind: 'search', text: 'injuries near schools before after street closure study' },
  { kind: 'page', text: PAGES.university.url },
  { kind: 'page', text: PAGES.health.url, worker: 'worker-1' },
  { kind: 'page', text: PAGES.statistics.url },
  { kind: 'search', text: 'school street parents shop owners survey', worker: 'worker-1' },
  { kind: 'page', text: PAGES.paper.url, worker: 'worker-1' },
  { kind: 'page', text: PAGES.handbook.url },
]
