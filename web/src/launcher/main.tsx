import { createRoot } from 'react-dom/client'

import '../style.css'
import { applyTheme } from '../features/appearance/theme'
import { InterfaceProvider } from '../interface/InterfaceProvider'
import { Launcher } from './Launcher'

applyTheme('auto')

const api = window.acpcLauncher

createRoot(document.getElementById('root') as HTMLElement).render(
  <InterfaceProvider>{api !== undefined && <Launcher api={api} />}</InterfaceProvider>,
)
