window.acpcLauncher.getStrings().then((strings) => {
  if (strings === null) return
  document.title = strings.windowTitle
  for (const element of document.querySelectorAll('[data-copy]')) {
    const value = strings[element.getAttribute('data-copy')]
    if (typeof value === 'string') element.textContent = value
  }
  for (const element of document.querySelectorAll('[data-copy-placeholder]')) {
    const value = strings[element.getAttribute('data-copy-placeholder')]
    if (typeof value === 'string') element.setAttribute('placeholder', value)
  }

  const remoteForm = document.querySelector('#remote-form')
  const remoteInput = remoteForm.querySelector('input')
  const remoteButton = remoteForm.querySelector('button')
  const remoteStatus = remoteForm.querySelector('[role="status"]')

  remoteForm.addEventListener('submit', async (event) => {
    event.preventDefault()
    remoteButton.disabled = true
    remoteStatus.textContent = ''
    try {
      remoteStatus.textContent = (await window.acpcLauncher.openHosted(remoteInput.value)) ?? ''
    } catch {
      remoteStatus.textContent = strings.openServerFailed
    } finally {
      remoteButton.disabled = false
    }
  })

  const localStatus = document.querySelector('#local-status')
  const openLocalButton = document.querySelector('#open-local')

  for (const key of ['data', 'workspace']) {
    const button = document.querySelector('#local-path-' + key)
    const value = document.querySelector('#local-path-' + key + '-value')
    button.addEventListener('click', async () => {
      button.disabled = true
      try {
        const chosen = await window.acpcLauncher.chooseLocal(key)
        if (chosen !== null) value.textContent = chosen
      } catch {
        localStatus.textContent = strings.chooserFailed
      } finally {
        button.disabled = false
      }
    })
  }

  openLocalButton.addEventListener('click', async () => {
    openLocalButton.disabled = true
    localStatus.textContent = ''
    try {
      localStatus.textContent = (await window.acpcLauncher.openLocal()) ?? ''
    } catch {
      localStatus.textContent = strings.openLocalFailed
    } finally {
      openLocalButton.disabled = false
    }
  })
})
