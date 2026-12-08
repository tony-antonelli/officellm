import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  base: '/app/',
  plugins: [react(), tailwindcss()],
  build: { outDir: 'dist/app', emptyOutDir: true },
  server: {
    port: 5173,
    strictPort: true,
    proxy: { '^/app/(api|auth)/': { target: 'http://localhost:8799' } },
  },
});
