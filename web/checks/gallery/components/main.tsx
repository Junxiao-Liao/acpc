import { createRoot } from 'react-dom/client'

import './components.css'
import { InterfaceProvider } from '../../../src/interface/InterfaceProvider'
import { ComponentsPage } from './ComponentsPage'

createRoot(document.getElementById('root') as HTMLElement).render(
  <InterfaceProvider>
    <ComponentsPage />
  </InterfaceProvider>,
)
