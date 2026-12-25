# UltraPXL website

A static Astro site for [UltraPXL](https://github.com/Avaxerrr/UltraPXL). Photos, video, music and Quick Edit are shown in actual Windows captures. The site ships local fonts and images, with no analytics or external scripts. See [credits](public/credits.txt).

## Review locally

Use Node.js 24 and npm. From the `website/` directory run `npm ci`, then `npm run review` and open `Review.html`. This generates an offline review page alongside the project. The credits link opens the adjacent public folder. For development run `npm run dev`.

The build fetches the latest public, stable GitHub release and checks for both Windows downloads. Set the optional `GH_TOKEN` environment variable for authenticated builds. Incomplete releases fail the build so existing deployments can continue to point to a complete release. No API token goes into the page.

## Tests

- `npm test` checks which releases and assets are accepted.
- Run `npm run build`, then `npm run preview -- --host 127.0.0.1 --port 4321`. In another terminal run `npm run check:ui` to exercise navigation, screenshots, the editing comparison, accessibility and the FAQ at five sizes. The tests use Edge on Windows. On Linux install Chromium with `npx playwright install --with-deps chromium`.
- Set `PREVIEW_URL` for a different preview address. Browser screenshots go into `test-results/`.

The build uses Astro’s programmatic entry point to allow normal Node shutdown on Windows. SVGO’s selector dependencies are pinned to patched versions. Check the need for those overrides when upgrading Astro.

## Deployment

The [website workflow](../.github/workflows/website.yml) publishes [UltraPXL on GitHub Pages](https://avaxerrr.github.io/UltraPXL/) when website files change on main or a stable release is published. It can also be run manually on main. Each build refreshes the version, links and download sizes. Only `website/dist/` is deployed. Set `SITE_ORIGIN` and `SITE_PATH` at build time to preview a different address.
