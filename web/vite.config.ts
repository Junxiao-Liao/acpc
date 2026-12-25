import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

import { hostedPageHeaders, keepFontsAsFiles } from './pageRules.ts'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: { assetsInlineLimit: keepFontsAsFiles },
  preview: { headers: hostedPageHeaders() },
})
