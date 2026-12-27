export function HarnessTile({ name }: { name: string }) {
  return (
    <span
      aria-hidden="true"
      className="flex size-9 shrink-0 items-center justify-center rounded-control bg-surface-hover font-medium text-text-secondary uppercase"
    >
      {name.slice(0, 1)}
    </span>
  )
}
