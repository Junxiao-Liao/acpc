import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

import { keepFontsAsFiles } from './pageRules.ts'

export default defineConfig({
  base: './',
  publicDir: false,
  plugins: [react(), tailwindcss()],
  build: {
    outDir: 'local-dist',
    assetsInlineLimit: keepFontsAsFiles,
    rollupOptions: { input: ['desktop-local.html', 'desktop-launcher.html'] },
  },
})
