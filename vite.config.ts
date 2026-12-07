import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  resolve: { alias: [{ find: /^opentype\.js$/, replacement: 'opentype.js/dist/opentype.js' }] },
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  build: { target: 'safari15', outDir: 'dist' },
});
