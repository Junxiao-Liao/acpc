import { pluralize } from './common'

const counted = (verb: string, singular: string) => (count: number) =>
  `${verb} ${count} ${pluralize(count, singular)}`

export const STEP_STRINGS = {
  verbs: {
    read: { next: 'Read', now: 'Reading', done: 'Read' },
    search: { next: 'Search', now: 'Searching', done: 'Searched' },
    edit: { next: 'Edit', now: 'Editing', done: 'Edited' },
    create: { next: 'Create', now: 'Creating', done: 'Created' },
    delete: { next: 'Delete', now: 'Deleting', done: 'Deleted' },
    move: { next: 'Move', now: 'Moving', done: 'Moved' },
    run: { next: 'Run', now: 'Running', done: 'Ran' },
    fetch: { next: 'Open', now: 'Opening', done: 'Opened' },
    use: { next: 'Use', now: 'Using', done: 'Used' },
  },
  summary: {
    read: counted('read', 'file'),
    search: (count: number) => (count === 1 ? 'searched once' : `searched ${count} times`),
    edit: counted('edited', 'file'),
    create: counted('created', 'file'),
    delete: counted('deleted', 'file'),
    move: counted('moved', 'file'),
    run: counted('ran', 'command'),
    fetch: counted('opened', 'page'),
    use: counted('used', 'tool'),
  },
  list: (parts: readonly string[]) => {
    const text = parts.join(', ')
    return text.charAt(0).toUpperCase() + text.slice(1)
  },
  toolOf: (tool: string, server: string) => `${tool} from ${server}`,
  inPlace: (what: string, where: string) => `${what} in ${where}`,
  quoted: (text: string) => `“${text}”`,
  moreFiles: (path: string, count: number) => `${path} and ${count} more`,
  thinking: 'Thinking',
  thought: 'Thought',
  thoughtFor: (duration: string) => `Thought for ${duration}`,
  duration: (seconds: number) => {
    if (seconds < 60) return `${seconds}s`
    const minutes = Math.floor(seconds / 60)
    return minutes < 60
      ? `${minutes}m ${seconds % 60}s`
      : `${Math.floor(minutes / 60)}h ${minutes % 60}m`
  },
  exitCode: (code: number) => `exit ${code}`,
  waiting: 'waiting',
  failed: 'failed',
  stopped: 'stopped',
  added: (count: number) => `+${count}`,
  removed: (count: number) => `−${count}`,
  lineCount: (added: number, removed: number) =>
    `${added} ${pluralize(added, 'line')} added, ${removed} removed`,
  gap: '⋯',
  hiddenLines: (count: number) => `${count} unchanged ${pluralize(count, 'line')}`,
  outputCut: 'Earlier output is not shown',
  input: 'Arguments',
  output: 'Output',
  command: 'Command',
  address: 'Address',
  image: (number: number) => `Image ${number}`,
  openImage: (name: string) => `Open ${name}`,
  imageSize: (width: number, height: number) => `${width} × ${height}`,
  previousImage: 'Previous image',
  nextImage: 'Next image',
  downloadImage: 'Download',
  changesOf: (path: string) => `Changes of ${path}`,
  showAll: (lines: number) => `Show all ${lines} lines`,
  showLess: 'Show less',
  decisions: {
    approve: 'Allowed',
    always_this_session: 'Always allowed',
    web_for_research: 'Allowed web reading for this research',
    deny: 'Denied',
    cancel: 'Dismissed',
  },
  answers: {
    accepted: 'Answered',
    declined: 'Declined',
    cancelled: 'Dismissed',
  },
  plan: 'Plan',
  planProgress: (done: number, all: number) => `${done} of ${all}`,
  planStatus: { done: 'Done', working: 'In progress', open: 'Open' },
} as const
