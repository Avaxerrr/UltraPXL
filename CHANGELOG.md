# UltraPXL changelog

[Project home](README.md) · [Roadmap](docs/product.md) · [Test methods](docs/verification.md)

These are development previews. The version numbers identify builds used in testing. The repository history groups 0.1.2 through 0.1.4 in one commit.

## Unreleased

- Adopted the [MIT License](LICENSE) for UltraPXL and included it in portable archives and per-user installations.

## 0.1.16

- Added linked comparison, zoom persistence, pixel sampling, a histogram, expanded EXIF details, a responsive filmstrip, animation stepping and slideshow looping.
- Added multipage TIFF and ICO navigation, supported SDR AVIF sequences, Radiance HDR, OpenEXR and farbfeld. Added experimental [high precision inspection](docs/color-management.md#high-precision-inspection) on HDR displays.
- Released large Fit textures after settling and fixed dark lines at tile boundaries during strong reductions.
- Added local folder refresh, file identity checks and stricter recycling and preload rules. Added explicit alpha-preserving clipboard output, Open with and wallpaper commands.
- Grouped menu actions and added keyboard toolbar focus, Windows theme tracking, high contrast and native maximize-button hit testing.
- Added a [portable ZIP packager](CONTRIBUTING.md#package-a-portable-preview), a [per-user installer](CONTRIBUTING.md#per-user-installation-and-testing), optional Windows registration and [stress and performance checks](docs/verification.md#desktop-results-for-0116).

## 0.1.15

- Reduced memory use for eligible large grayscale and opaque color stills. Full-resolution samples stay available for inspection, thumbnails, copying and printing.
- Added separate benchmark columns for stored and expanded pixel bytes. See [memory and timing measurements](docs/verification.md#desktop-results-for-0115) and the [optional pixel comparison](CONTRIBUTING.md#optional-large-image-comparison).

## 0.1.14

- Extended full-resolution JPEG, PNG, TIFF and BMP viewing to 32,768 pixels per side and 1 GiB of decoded pixels when memory permits. The other format limits and preload budget remain in place.
- Accelerated SDR rendering for opaque 10-bit BT.2020 PQ and HLG AVIFs with explicit color tags. Avoided the full lookup table setup on small BT.709 PQ images.
- Corrected 16-bit still PNG rounding, including alpha, interlacing and rotated photos. The working image remains 8-bit BGRA.
- Removed a redundant full-frame write during RAW display conversion. Added [pixel comparisons](CONTRIBUTING.md#optional-camera-corpus) against stock LibRaw.
- Added per-visit benchmark results and an optional slowdown threshold. See [performance and limits](docs/verification.md#desktop-results-for-0114).

## 0.1.13

- Accelerated SDR display of opaque 10-bit BT.709 PQ AVIF images without an ICC profile. Native HDR output remains future work.
- Added an optional four-thread LibRaw build with a stock decoder fallback. See [setup](README.md#camera-raw-setup) and [measurements](docs/verification.md#desktop-results-for-0113) for the memory trade-off.
- Added **RAW camera previews** to Settings. Turn it off to show only the developed frame in the main view.

## 0.1.12

This preview combines milestones 0.1.9 through 0.1.12.

- Extended HEIF support to JPEG payloads and additional compressed or uncompressed RGB layouts. Open merged RGB and CMYK Photoshop images with transparency.
- Added an [optional camera decoder](README.md#camera-raw-setup) and marked embedded previews. Move on after a preview draws or wait for full detail.
- Added memory checks and visible GPU tiles for images over 384 MiB, with a 512 MiB ceiling and unchanged 16,384-pixel side limit.
- Added [SDR color management](docs/color-management.md) for supported embedded and monitor profiles, with profile status in the image information panel.

## 0.1.8

This preview combines the planned 0.1.7 static-format work and the 0.1.8 playback milestone with the photo viewer tools.

- Added built-in HEIC/HEIF, AVIF, JPEG XL, TGA, QOI and Netpbm support, plus limited SVG and merged PSD previews and optional Windows RAW decoding. See [format limits](README.md#formats-and-limits).
- Added automatic GIF, WebP and APNG playback, pause and replay. Animation decoding uses one pending frame and a separate canvas limit.
- Added a native settings dialog with 18 editable shortcuts, adjustable slideshow timing and sorting by name, date modified, size or type.
- Added a scrollable EXIF panel, clickable thumbnails, a transparency grid, always-on-top mode and native single-page printing.
- Protected queued arrow taps from timer resets on frequent redraws. A pending selection keeps the last composited animation frame visible.

## 0.1.6

- Added a [decoder selection layer](docs/architecture.md#decoding-engine) for full-resolution JPEG and PNG images. Eligible files use Rust libraries. Windows Imaging Component (WIC) covers other variants. WebP continues to use `image-webp`.
- Let supported decoders stop work when a newer selection takes priority. Kept the same size limits and full-detail inspection behavior.
- Added the decoder name to benchmark reports and an optional local pixel comparison against WIC. [Measurements](docs/verification.md#desktop-results-for-016) include the cases where memory or latency increased.

## 0.1.5

- Added synchronized DXGI presentation with a Direct2D window fallback. Changed large texture replacement to limit retained upload memory.
- Improved natural sorting and initial neighbor lookup in large folders. Added GPU readback checks for zoom, rotation and resize. [Results](docs/verification.md#desktop-results-for-015)

## 0.1.4

- Limited the second predicted photo to quick navigation and released extra frames when switching to detailed inspection.
- Delayed the keyboard loading indicator by up to 75 ms while keeping the previous image visible. A completed image can appear immediately.
- Improved EXIF rotation and separated decoding, uploads and presentation in performance reports. [Results](docs/verification.md#desktop-results-for-014)

## 0.1.3

- Added directional preloading and brief reuse of the previous photo, subject to the shared memory budget.
- Added three saved speeds for held keys and forward/reverse benchmark routes. [Results](docs/verification.md#desktop-results-for-013)

## 0.1.2

- Stopped zoom-out at Fit. Reduced temporary copies and reused decoder and graphics resources.
- Added opt-in, local CSV benchmarks for single images and folders. [Results](docs/verification.md#desktop-results-for-012)

## 0.1.1

- First tracked Windows viewer with a custom frame, folder navigation, Fit and actual pixels, pan, rotation, slideshow, fullscreen and Windows file actions.
- Reduced idle memory after browsing and gated repeated navigation on successful draws to avoid skipping images. [Regression check](docs/verification.md#011-memory-and-navigation-regression-check)
