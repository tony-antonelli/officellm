import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  base: '/s/',
  plugins: [react(), tailwindcss()],
  build: { outDir: 'dist/s', emptyOutDir: true },
  server: {
    proxy: {
      '^/s/[^/]+/(api|file)$': {
        target: process.env.SHARE_API ?? 'https://officellm-api-staging.ltanh-2604-47f.workers.dev',
        changeOrigin: true,
        rewrite: (p) => p.replace(/^\/s\/([^/]+)\/api$/, '/v1/shared/$1').replace(/^\/s\/([^/]+)\/file$/, '/v1/shared/$1/file'),
      },
    },
  },
});
