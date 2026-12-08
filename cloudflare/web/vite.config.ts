import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { fileURLToPath } from 'node:url';

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
const repo = here('../../');

export default defineConfig({
  root: repo,
  base: '/app/',
  envDir: repo,
  plugins: [react()],
  resolve: {
    alias: [
      { find: '@tauri-apps/api/core', replacement: here('./shim/core.ts') },
      { find: '@tauri-apps/api/event', replacement: here('./shim/event.ts') },
      { find: '@tauri-apps/api/app', replacement: here('./shim/app.ts') },
      { find: '@tauri-apps/api/window', replacement: here('./shim/window.ts') },
      { find: '@tauri-apps/api/webview', replacement: here('./shim/webview.ts') },
      { find: '@tauri-apps/plugin-dialog', replacement: here('./shim/dialog.ts') },
      { find: '@tauri-apps/plugin-opener', replacement: here('./shim/opener.ts') },
    ],
  },
  build: { outDir: here('./dist/app'), emptyOutDir: true, target: 'es2022' },
  server: {
    port: 5173,
    strictPort: true,
    fs: { allow: [repo] },
    watch: { ignored: ['**/src-tauri/**', '**/cloudflare/backend/**', '**/content/**'] },
    proxy: { '^/app/(api|auth)/': { target: 'http://localhost:8799' } },
  },
});
