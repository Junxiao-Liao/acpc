import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'vite'

export default defineConfig({
  base: './',
  publicDir: false,
  plugins: [react(), tailwindcss()],
  build: {
    outDir: 'local-dist',
    rollupOptions: { input: 'desktop-local.html' },
  },
})
