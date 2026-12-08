import { cloudflareTest, readD1Migrations } from '@cloudflare/vitest-plugin';
import { defineConfig } from 'vitest/config';

export default defineConfig(async () => {
  const migrations = await readD1Migrations('./migrations');
  return {
    plugins: [
      cloudflareTest({
        wrangler: { configPath: './wrangler.jsonc' },
        miniflare: {
          bindings: {
            TEST_MIGRATIONS: migrations,
            PUBLIC_URL: 'https://api.test',
            WEB_URL: 'https://web.test',
            WEB_DEV_ORIGINS: 'http://localhost:5173',
            GOOGLE_CLIENT_ID: 'google-id',
            GOOGLE_CLIENT_SECRET: 'google-secret',
            GITHUB_CLIENT_ID: 'github-id',
            GITHUB_CLIENT_SECRET: 'github-secret',
            ADMIN_TOKEN: 'admin-test-token',
            FREE_ROUTER_URL: 'https://router.test/v1',
            FREE_ROUTER_KEY: 'router-secret',
            FREE_PER_MINUTE: '3',
          },
        },
      }),
    ],
    test: { setupFiles: ['./test/setup.ts'] },
  };
});
