export function Greeting({ title, note }: { title: string; note?: string }) {
  return (
    <>
      <h2 className="text-greeting font-medium tracking-tight text-balance">{title}</h2>
      {note !== undefined && <p className="mt-2 text-text-secondary">{note}</p>}
    </>
  )
}
