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
    remoteStatus.textContent = 'Could not open the server.'
  } finally {
    remoteButton.disabled = false
  }
})

const localStatus = document.querySelector('#local-status')
const openLocalButton = document.querySelector('#open-local')

for (const key of ['registry', 'data', 'workspace']) {
  const button = document.querySelector('#local-path-' + key)
  const value = document.querySelector('#local-path-' + key + '-value')
  button.addEventListener('click', async () => {
    button.disabled = true
    try {
      const chosen = await window.acpcLauncher.chooseLocal(key)
      if (chosen !== null) value.textContent = chosen
    } catch {
      localStatus.textContent = 'Could not open the chooser.'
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
    localStatus.textContent = 'Could not open local mode.'
  } finally {
    openLocalButton.disabled = false
  }
})
