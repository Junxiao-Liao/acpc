const form = document.querySelector('form')
const input = document.querySelector('input')
const button = document.querySelector('button')
const status = document.querySelector('[role="status"]')

form.addEventListener('submit', async (event) => {
  event.preventDefault()
  button.disabled = true
  status.textContent = ''
  try {
    status.textContent = (await window.acpcLauncher.openHosted(input.value)) ?? ''
  } catch {
    status.textContent = 'Could not open the server.'
  } finally {
    button.disabled = false
  }
})
