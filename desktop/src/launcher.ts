type LauncherStrings = {
  windowTitle: string
  openServerFailed: string
  chooserFailed: string
  openLocalFailed: string
  [key: string]: unknown
}

type LauncherApi = {
  getStrings: () => Promise<LauncherStrings | null>
  openHosted: (value: string) => Promise<string | null>
  chooseLocal: (key: 'data' | 'workspace') => Promise<string | null>
  openLocal: () => Promise<string | null>
}

interface Window {
  acpcLauncher: LauncherApi
}

void window.acpcLauncher.getStrings().then((strings) => {
  if (strings === null) return
  document.title = strings.windowTitle
  for (const element of document.querySelectorAll('[data-copy]')) {
    const value = strings[element.getAttribute('data-copy') ?? '']
    if (typeof value === 'string') element.textContent = value
  }
  for (const element of document.querySelectorAll('[data-copy-placeholder]')) {
    const value = strings[element.getAttribute('data-copy-placeholder') ?? '']
    if (typeof value === 'string') element.setAttribute('placeholder', value)
  }

  const remoteForm = document.querySelector<HTMLFormElement>('#remote-form')
  const remoteInput = remoteForm?.querySelector<HTMLInputElement>('input')
  const remoteButton = remoteForm?.querySelector<HTMLButtonElement>('button')
  const remoteStatus = remoteForm?.querySelector<HTMLElement>('[role="status"]')
  if (remoteForm !== null && remoteInput !== null && remoteInput !== undefined && remoteButton !== null && remoteButton !== undefined && remoteStatus !== null && remoteStatus !== undefined) {
    remoteForm.addEventListener('submit', (event) => {
      event.preventDefault()
      void (async () => {
        remoteButton.disabled = true
        remoteStatus.textContent = ''
        try {
          remoteStatus.textContent = (await window.acpcLauncher.openHosted(remoteInput.value)) ?? ''
        } catch {
          remoteStatus.textContent = strings.openServerFailed
        } finally {
          remoteButton.disabled = false
        }
      })()
    })
  }

  const localStatus = document.querySelector<HTMLElement>('#local-status')
  const openLocalButton = document.querySelector<HTMLButtonElement>('#open-local')

  for (const key of ['data', 'workspace'] as const) {
    const button = document.querySelector<HTMLButtonElement>(`#local-path-${key}`)
    const value = document.querySelector<HTMLElement>(`#local-path-${key}-value`)
    if (button === null || value === null || localStatus === null) continue
    button.addEventListener('click', () => {
      void (async () => {
        button.disabled = true
        try {
          const chosen = await window.acpcLauncher.chooseLocal(key)
          if (chosen !== null) value.textContent = chosen
        } catch {
          localStatus.textContent = strings.chooserFailed
        } finally {
          button.disabled = false
        }
      })()
    })
  }

  if (openLocalButton !== null && localStatus !== null) {
    openLocalButton.addEventListener('click', () => {
      void (async () => {
        openLocalButton.disabled = true
        localStatus.textContent = ''
        try {
          localStatus.textContent = (await window.acpcLauncher.openLocal()) ?? ''
        } catch {
          localStatus.textContent = strings.openLocalFailed
        } finally {
          openLocalButton.disabled = false
        }
      })()
    })
  }
})
