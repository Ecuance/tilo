/// <reference types="vitest/config" />
import {defineConfig} from 'vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';

// Front du back-office Tilo (ADR 0004) : Inertia + React 19 + Astryx, servi par Laravel Rust.
export default defineConfig({
  plugins: [
    laravel({input: 'resources/js/app.tsx', refresh: ['resources/views/**'], detectTls: false}),
    react(),
  ],
  server: {host: 'localhost', watch: {ignored: ['**/storage/**', '**/target/**']}},
  build: {target: 'es2022', sourcemap: false},
  test: {
    environment: 'happy-dom',
    globals: true,
    setupFiles: ['./resources/js/test/setup.ts'],
    css: false,
  },
});
