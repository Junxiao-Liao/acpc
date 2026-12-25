export function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return count === 1 ? singular : plural
}

const compactNumber = (value: number): string =>
  new Intl.NumberFormat('en-GB', { notation: 'compact', maximumFractionDigits: 1 }).format(value)

const NAME_LENGTH = 48

export function quoted(name: string): string {
  const letters = [...name]
  if (letters.length <= NAME_LENGTH) return `“${name}”`
  const start = letters.slice(0, NAME_LENGTH).join('')
  const lastSpace = start.lastIndexOf(' ')
  return `“${lastSpace > NAME_LENGTH / 2 ? start.slice(0, lastSpace) : start}…”`
}

export function joinParts(
  parts: readonly (string | null | undefined | false)[],
  separator = ' · ',
): string {
  return parts
    .filter((part): part is string => typeof part === 'string' && part !== '')
    .join(separator)
}

export const COMMON_STRINGS = {
  brand: 'acpc',
  locale: 'en-GB',
  actions: {
    add: 'Add',
    back: 'Back',
    more: 'More',
    close: 'Close',
    copy: 'Copy',
    copied: 'Copied',
    download: 'Download',
    retry: 'Try again',
    cancel: 'Cancel',
    edit: 'Edit',
    remove: 'Remove',
    save: 'Save',
  },
  status: {
    running: 'Running',
    failed: 'Failed',
    cancelled: 'Cancelled',
    waiting: 'Waiting',
    queued: 'Queued',
    done: 'Done',
  },
  workers: {
    defaultCostCurrency: 'USD',
    elapsedLabel: (seconds: number) =>
      seconds < 60
        ? `${seconds}s`
        : seconds < 3600
          ? `${Math.floor(seconds / 60)}m`
          : `${Math.floor(seconds / 3600)}h`,
    contextUsageLabel: (used: number, size?: number) =>
      size === undefined ? compactNumber(used) : `${compactNumber(used)} of ${compactNumber(size)}`,
    costUsageLabel: (partial: boolean, amount: string, currency: string) =>
      `${partial ? '~' : ''}${amount} ${currency}`,
  },
  separators: {
    colon: ': ',
    dot: ' · ',
  },
} as const
