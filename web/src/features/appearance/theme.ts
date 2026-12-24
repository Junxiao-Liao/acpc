export type ThemeChoice = 'auto' | 'light' | 'dark'

const storageKey = 'acpc-theme'

export function themeChoice(value: unknown): ThemeChoice {
  return value === 'light' || value === 'dark' || value === 'auto' ? value : 'auto'
}

export function storedTheme(): ThemeChoice {
  try {
    const value = window.localStorage.getItem(storageKey)
    return themeChoice(value)
  } catch {
    return 'auto'
  }
}

export function applyTheme(choice: ThemeChoice) {
  const root = document.documentElement
  if (choice === 'auto') delete root.dataset.theme
  else root.dataset.theme = choice
  const dark =
    choice === 'dark' ||
    (choice === 'auto' && window.matchMedia('(prefers-color-scheme: dark)').matches)
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute('content', dark ? '#141b19' : '#f8f6ef')
}

export function rememberTheme(choice: ThemeChoice) {
  try {
    window.localStorage.setItem(storageKey, choice)
  } catch {}
  applyTheme(choice)
}

export function applyStoredTheme() {
  applyTheme(storedTheme())
}
