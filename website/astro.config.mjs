import { defineConfig } from 'astro/config';

export default defineConfig({
  site: process.env.SITE_ORIGIN || 'https://avaxerrr.github.io',
  base: process.env.SITE_PATH || '/UltraPXL/',
  devToolbar: { enabled: false },
});
