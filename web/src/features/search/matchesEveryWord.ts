export function matchesEveryWord(text: string, query: string): boolean {
  const searched = text.toLocaleLowerCase()
  return query
    .toLocaleLowerCase()
    .split(/\s+/)
    .every((word) => searched.includes(word))
}
