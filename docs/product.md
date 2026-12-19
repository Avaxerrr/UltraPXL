# Product scope and roadmap

[Project home](../README.md) · [Interface](interface.md) · [Architecture](architecture.md) · [Verification](verification.md)

## What should feel familiar

The reference is classic Windows Photo Viewer. The selected photo gets the window immediately. Previous, next, zoom, fit, rotate, slideshow, and delete stay within easy reach. A modern custom frame gives the image more room.

The defining test is a folder of large photos. Double-click one near the middle. Hold Right, release it, then scroll over a face. The viewer should settle on the intended photo, keep the face under the pointer, and stay responsive throughout.

**Agreed constraints** include Windows 10 and 11 x64, Rust, adaptive memory use, an open-source project, and video playback in a later phase. The first milestone should run locally without an installer.

**Proposed product guardrails** keep the viewer local and useful offline. No account, telemetry, splash screen, mandatory library import, background indexing service, or resident process after exit. Access a network or cloud-backed file only through the file system when the user opens or browses its location. Avoid speculative reads that could download online-only neighbors.

## Image fidelity and efficiency

**Agreed.** UltraPXL should open and browse photos quickly, use resources efficiently, and preserve the photograph. A photographer deciding where to crop should be able to judge the entire composition, zoom into a small distraction, and pan to another corner without waiting for the image to sharpen.

- **Keep the selected photo at full resolution by default.** Fit shows the whole oriented frame. Once the photo is ready, switching to actual pixels and panning must use the detail already loaded. Never silently substitute a thumbnail or lower the resolution under memory pressure.
- **Respect the source.** Viewing and rotating leave the file and metadata intact. Apply orientation and display scaling without automatic sharpening, denoising, saturation, contrast, or other creative adjustments. Copy uses the full oriented image, even when the window shows a smaller view.
- **Spend memory where it helps.** A 50 MP photo needs about 191 MiB for one 4-byte-per-pixel buffer. Look for duplicate buffers, redundant work, and unused preloads. Preserve responsive controls and ordered navigation. Evaluate both peak and settled memory alongside the time to see and inspect the image.

Reduced-resolution browsing is a possible future opt-in experiment. It would need a clear indication of incomplete detail, original-resolution inspection and copying, and checks for changes in sharpness or zoom latency. There is no such mode in 0.1.6.

Color fidelity is a separate goal. The current 8-bit display path does not provide end-to-end ICC color management. Future work should test embedded profiles, monitor profiles, wide-gamut images and higher bit depths against known references before claiming color accuracy.

## First photo release

The following scope is proposed. Each row describes a user-visible acceptance condition.

| Area | Expected behavior |
| --- | --- |
| Open | Accept an Explorer file path, Open dialog selection, or dropped file. Start the chosen file before listing its folder. A launch without a path offers Open and a drop target. |
| Browse | List supported files in the same folder, non-recursively. Default to natural filename order, so `2.jpg` precedes `10.jpg`. Use a deterministic tie-break. Stop at the ends. Keep the selection by file identity when the list changes. |
| Navigate early | While discovery is pending, remember bounded navigation intent relative to the opened file. Apply it once the order is known. A new Open supersedes it. A listing failure leaves the opened photo usable. |
| View | Fit the oriented photo without stretching or upscaling small images by default. Support actual pixels, pointer-centered zoom, drag-to-pan, and fullscreen. Preserve the selected viewing mode on resize. |
| Detail | Decode the selected photo at full resolution within supported limits. At 100%, map each decoded pixel to one physical display pixel. Explain size or memory limits when the image cannot be shown. |
| Rotate | Honor EXIF orientation, including mirrored cases. Apply manual quarter-turns to the view only. Reset manual rotation on a fresh open. Leave file contents and timestamps alone. |
| Slideshow | Advance through readable photos at a configurable interval. Allow pause, resume, and exit. Skip broken files and stop if none are readable. |
| File actions | Copy the displayed image or its path, open the containing folder, show properties, print, and move to the Recycle Bin. Register as an optional handler during distribution. Respect the user's choice of default app. |
| Remember | Save window placement, appearance, and input preferences locally. Restore onto an available monitor. Recover from invalid settings with defaults. |
| Errors | Explain unreadable, unsupported, missing, or oversized files in the window. Keep Open, Retry, and available navigation usable. Never identify a previous photo as the failed file. |

### File safety

- Viewing, zooming, and rotating never write back to the image. Permanent edits would need a separate design.
- Commands that act on a file require a matching selection and displayed image. Disable them while a new selection is pending. For deletion, capture the intended file, confirm with its filename, and recheck its identity before acting.
- Request recycling only. If unavailable, cancel with an explanation. Never silently switch to permanent deletion. On confirmed success, remove the item from the affected folder. If it is still selected, choose the next file, the previous file, or the empty state. Preserve any newer selection.
- Release read handles after decoding. If a file changes while open, invalidate obsolete previews and textures. Reopening a replaced file must show the new contents.

## Media coverage

| Stage | Proposed coverage | Conditions |
| --- | --- | --- |
| First milestone | JPEG, including common JFIF files, and PNG | Check orientation, transparency, dimensions, malformed data, and memory bounds. |
| Photo release | Add BMP, static WebP, GIF including animation, TIFF, and ICO | For multipage TIFF show page one and identify it. Pick a suitable ICO size. Test GIF timing, looping, and disposal. Document any unsupported variants. |
| Later images | HEIC/HEIF, AVIF, JPEG XL, animated WebP, APNG, SVG, TGA, QOI, PSD previews, camera RAW | Evaluate decoder availability, fidelity, licensing, memory use, and startup cost per format. Clearly label embedded previews. |
| Later video | Start with one local MP4 sample with H.264 video and audio. Evaluate MOV, MKV, WebM, AVI, M4V, WMV, HEVC, VP9, and AV1 | Test container, video codec, audio codec, and available acceleration together before advertising support. |

Validate content during decoding. A recognized extension alone does not guarantee support. Keep a single capability list for the Open dialog, folder filtering, and error messages.

## Later experiences

**Mixed media.** In a folder containing a JPEG, MP4, and PNG, Right should eventually open the video in the same window. Right again should stop its audio and show the PNG. Use the same frame and navigation, swapping in a scrubber, time, play/pause, volume, and fullscreen controls. Start playback services only on demand. Decide autoplay and mute defaults before that milestone.

**Further candidates.** Seeking, single-frame stepping, playback speed, looping, subtitles, snapshots, hardware decoding, and HDR are separate playback milestones. For photos, consider an on-demand thumbnail strip, EXIF panel, comparison, color management, pixel sampling, and always-on-top. Editing, catalog management, and a plugin system are outside the first release.

## Delivery order

**0.1.6.** Choose between specialized Rust decoders and Windows Imaging Component. Cancel obsolete work where supported. Require the same full-size output, orientation and admission limits for every decoder.

**0.1.5.** Use synchronized DXGI presentation with a Direct2D window fallback. Limit large texture reuse and accelerate sorting and the initial neighbor lookup. Keep the same image decoding, Fit, actual pixels, navigation pacing and prediction budget.

**0.1.4.** Limit two-photo lookahead to rapid browsing, trim extra frames during inspection, avoid flashing a loading label on fast keyboard steps and speed up EXIF rotations. [Benchmark reports](verification.md#benchmark-mode) now distinguish cache hits, decode costs, texture uploads and presentation waits.

**0.1.3.** Prepare full-resolution neighbors ahead of travel, reuse the previous image briefly when space permits, and reduce speculative memory on idle. The [held-key speed](interface.md#continuous-browsing) setting applies only during continuous browsing. Full-resolution inspection and copying stay available immediately on a successful load.

**0.1.2.** Zoom-out stops at Fit. The viewer reuses decoder and graphics resources, reduces temporary copies, and includes an [opt-in benchmark](verification.md#benchmark-mode). The stages below describe the wider release plan. Several features across stages 1–4 are already available in the [current build](../README.md#try-it).

| Stage | Deliverable | Exit condition |
| --- | --- | --- |
| 1. Opening path | Native window, JPEG/PNG, basic navigation, timing markers | Pass the [first milestone tests](verification.md#first-milestone) and capture the first release-build baseline. |
| 2. Interaction | GPU rendering, zoom, pan, rotation, adaptive preloading, fast traversal | Pass stale-result, memory-pressure, and interaction tests on a large folder. |
| 3. Window and controls | Custom frame, toolbar, keyboard access, fullscreen, preferences | Pass the Windows 10/11, DPI, keyboard, and monitor checks. |
| 4. Photo release | Remaining photo formats, slideshow, file actions, error recovery | Verify the published format matrix and file safety. Record performance gaps and resolve release blockers. |
| 5. Public distribution | License, dependency notices, optional file association registration and packaging | Decide portable versus installer, validate a clean machine and removal, and complete name and license review before public release. |
| 6. Video | Mixed-folder prototype, then expanded playback | Demonstrate stop/seek correctness and verify the photo-only startup path is unchanged. |

The packaging decision can move independently of the video prototype. No license, publisher identity, website, or distribution channel has been selected.
