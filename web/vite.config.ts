import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Static-only bundle: relative base so the app works under /redline/, /redline/latest/ and
// any Vercel preview. The simulation worker is a module worker; the wasm binary is an asset
// resolved through `new URL(..., import.meta.url)` inside the wasm-pack glue.
export default defineConfig({
  base: './',
  plugins: [react()],
  worker: {
    format: 'es',
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: 'es2022',
  },
});
