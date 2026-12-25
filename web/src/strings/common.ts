export function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return count === 1 ? singular : plural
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
    close: 'Close',
    copy: 'Copy',
    copied: 'Copied',
    delete: 'Delete',
    retry: 'Try again',
    cancel: 'Cancel',
    edit: 'Edit',
    remove: 'Remove',
    save: 'Save',
    more: 'More',
  },
  labels: {
    conversations: 'Conversations',
  },
  roles: {
    lead: 'Lead',
    middle: 'Middle',
    worker: 'Worker',
  },
  status: {
    pending: 'Pending',
    running: 'Running',
    paused: 'Paused',
    completed: 'Completed',
    failed: 'Failed',
    cancelled: 'Cancelled',
    unavailable: 'Status unavailable',
    waiting: 'Waiting',
    queued: 'Queued',
    done: 'Done',
  },
  tiers: {
    solo: '1-tier',
    two: '2-tier',
    three: '3-tier',
  },
  workers: {
    treeBranch: '↳',
    defaultCostCurrency: 'USD',
    elapsedLabel: (seconds: number) =>
      seconds < 60
        ? `${seconds}s`
        : seconds < 3600
          ? `${Math.floor(seconds / 60)}m`
          : `${Math.floor(seconds / 3600)}h`,
    contextUsageLabel: (used: number, size?: number) =>
      size === undefined ? `ctx ${used}` : `ctx ${used}/${size}`,
    costUsageLabel: (partial: boolean, amount: string, currency: string) =>
      `${partial ? '~' : ''}${amount} ${currency}`,
  },
  separators: {
    middleDot: ' · ',
    middleDotSuffix: (value: string) => ` · ${value}`,
  },
} as const
