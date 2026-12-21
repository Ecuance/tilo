/// <reference types="vitest/config" />
import {defineConfig} from 'vite';
import react from '@vitejs/plugin-react';

// PWA de la borne de table (F-RES-12, ADR 0005), servie en production par le binaire tilo-borne.
// En développement, l'API est relayée vers tilo-borne lancé en local (TILO_BORNE_SANS_TLS=1).
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5174,
    strictPort: true,
    host: 'localhost',
    proxy: {'/api': 'http://127.0.0.1:8444'},
  },
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: true,
    sourcemap: false,
    chunkSizeWarningLimit: 1500,
  },
  test: {
    environment: 'happy-dom',
    globals: true,
    setupFiles: ['./src/test/setup.ts'],
    css: false,
  },
});
