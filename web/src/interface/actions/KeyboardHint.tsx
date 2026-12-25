export function KeyboardHint({ keys }: { keys: string }) {
  return (
    <kbd className="inline-flex h-5 min-w-5 items-center justify-center rounded-small border border-border bg-surface-hover px-1.5 font-sans text-note text-text-tertiary touch:hidden">
      {keys}
    </kbd>
  )
}
