const SIDEBAR_KEY = 'acpc-sidebar'
const PANEL_KEY = 'acpc-panel-width'

function read(key: string): string | null {
  try {
    return window.localStorage.getItem(key)
  } catch {
    return null
  }
}

function write(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value)
  } catch {}
}

export const sidebarWasCollapsed = () => read(SIDEBAR_KEY) === 'collapsed'

export const rememberSidebar = (collapsed: boolean) =>
  write(SIDEBAR_KEY, collapsed ? 'collapsed' : 'open')

export function rememberedPanelWidth(): number | null {
  const width = Number(read(PANEL_KEY))
  return Number.isFinite(width) && width > 0 ? width : null
}

export const rememberPanelWidth = (width: number) => write(PANEL_KEY, String(width))
