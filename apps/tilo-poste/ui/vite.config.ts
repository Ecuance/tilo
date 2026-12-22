/// <reference types="vitest/config" />
import {defineConfig} from 'vite';
import react from '@vitejs/plugin-react';

// Front du poste Tilo, servi par Tauri 2 (ADR 0004). Port fixe : voir src-tauri/tauri.conf.json.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {port: 5173, strictPort: true, host: 'localhost'},
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: true,
    sourcemap: false,
    // Application locale embarquée par Tauri (aucun téléchargement réseau) : un seul paquet.
    chunkSizeWarningLimit: 1500,
  },
  test: {
    environment: 'happy-dom',
    globals: true,
    setupFiles: ['./src/test/setup.ts'],
    css: false,
    // Écrans complets (Astryx) : marges larges pour rester stable quand la machine compile en
    // parallèle (plusieurs agents) ; un test lent n'est pas relancé (CLAUDE.md).
    testTimeout: 30_000,
  },
});
