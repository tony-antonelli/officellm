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
            GOOGLE_CLIENT_ID: 'google-id',
            GOOGLE_CLIENT_SECRET: 'google-secret',
            GITHUB_CLIENT_ID: 'github-id',
            GITHUB_CLIENT_SECRET: 'github-secret',
            ADMIN_TOKEN: 'admin-test-token',
          },
        },
      }),
    ],
    test: { setupFiles: ['./test/setup.ts'] },
  };
});
