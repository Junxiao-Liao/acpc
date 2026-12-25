import { useEffect } from 'react'

export function useDocumentTitle(title: string): void {
  useEffect(() => {
    const previous = document.title
    if (title !== '') document.title = title
    return () => {
      document.title = previous
    }
  }, [title])
}
