import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath, URL } from 'node:url'
import ts from 'typescript'

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [{
    name: 'xterm-typescript',
    enforce: 'pre',
    transform(source, id) {
      if (!id.includes('/@xterm/xterm/src/') || !id.endsWith('.ts')) return;
      return { code: ts.transpileModule(source, { compilerOptions: {
        experimentalDecorators: true, target: ts.ScriptTarget.ES2022,
        module: ts.ModuleKind.ESNext, useDefineForClassFields: false,
      } }).outputText, map: null };
    },
  }, react()],
  resolve: {
    alias: {
      'xterm-split': fileURLToPath(new URL('./node_modules/@xterm/xterm/src/browser/public/Terminal.ts', import.meta.url)),
      browser: fileURLToPath(new URL('./node_modules/@xterm/xterm/src/browser', import.meta.url)),
      common: fileURLToPath(new URL('./node_modules/@xterm/xterm/src/common', import.meta.url)),
      vs: fileURLToPath(new URL('./node_modules/@xterm/xterm/src/vs', import.meta.url)),
      headless: fileURLToPath(new URL('./node_modules/@xterm/xterm/src/headless', import.meta.url)),
    },
  },
  build: {
    chunkSizeWarningLimit: 300,
    rolldownOptions: { output: { manualChunks(id) {
      if (id.includes('/@xterm/xterm/src/common/')) return 'terminal-common';
      if (id.includes('/@xterm/xterm/src/browser/')) return 'terminal-browser';
    } } },
  },
  server: {
    proxy: {
      '/v1': 'http://127.0.0.1:8080',
      '/api': 'http://127.0.0.1:8080',
    },
  },
})
