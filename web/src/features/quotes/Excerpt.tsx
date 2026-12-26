export function Excerpt({ text }: { text: string }) {
  return (
    <blockquote className="max-h-[4lh] overflow-y-auto border-l-2 border-border-strong pl-2.5 text-meta whitespace-pre-wrap text-text-secondary wrap-anywhere">
      {text}
    </blockquote>
  )
}
