import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

import { hostedPageHeaders, keepFontsAsFiles } from './pageRules.ts'

export default defineConfig({
  root: 'checks/gallery/components',
  publicDir: false,
  plugins: [react(), tailwindcss()],
  build: {
    outDir: '../../../components-dist',
    emptyOutDir: true,
    assetsInlineLimit: keepFontsAsFiles,
  },
  preview: { headers: hostedPageHeaders() },
})
