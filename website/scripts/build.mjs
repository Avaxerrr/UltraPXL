import { build } from 'astro';

// Let Node finish pending work before exiting on Windows.
await build({});
