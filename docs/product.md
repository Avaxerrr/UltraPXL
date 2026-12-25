# Product scope and roadmap

[Project home](../README.md) · [Interface](interface.md) · [Architecture](architecture.md) · [Verification](verification.md)

**Scope of this document.** The [current preview](../README.md#get-started) supports still and animated images, local video, audio queues, non-destructive editing, printing and slideshows. This roadmap includes proposed acceptance criteria beyond the preview. See the [changelog](../CHANGELOG.md) for implemented milestones.

## What should feel familiar

The reference is classic Windows Photo Viewer. The selected photo gets the window immediately. Previous, next, zoom, fit, rotate, slideshow, and delete stay within easy reach. A modern custom frame gives the image more room.

The defining test is a folder of large photos. Double-click one near the middle. Hold Right, release it, then scroll over a face. The viewer should settle on the intended photo, keep the face under the pointer, and stay responsive throughout.

**Agreed constraints** include Windows 10 and 11 x64, Rust, adaptive memory use, an open-source project, and optional local video playback. The portable edition runs without installation.

**Proposed product guardrails** keep the viewer local and useful offline. No account, usage telemetry, splash screen, mandatory library import or background indexing service. The installed app can run a verified one-time upgrade on exit. Access a network or cloud-backed file only through the file system when the user opens or browses its location. Avoid speculative reads that could download online-only neighbors.

## Image fidelity and efficiency

**Agreed.** UltraPXL should open and browse photos quickly, use resources efficiently, and preserve the photograph. A photographer deciding where to crop should be able to judge the entire composition, zoom into a small distraction, and pan to another corner without waiting for the image to sharpen.

- **Keep the selected photo at full resolution by default.** Fit shows the whole oriented frame. Once the photo is ready, switching to actual pixels and panning must use the detail already loaded. Never silently substitute a thumbnail or lower the resolution under memory pressure.
- **Respect the source.** Viewing and rotating leave the file and metadata intact. Apply orientation and display scaling without automatic sharpening, denoising, saturation, contrast, or other creative adjustments. Copy uses the full oriented image, even when the window shows a smaller view.
- **Spend memory where it helps.** A 50 MP photo needs about 191 MiB for one 4-byte-per-pixel buffer. Look for duplicate buffers, redundant work, and unused preloads. Preserve responsive controls and ordered navigation. Evaluate both peak and settled memory alongside the time to see and inspect the image.

Only RAW uses a labeled, temporary embedded JPEG while developing the full sensor image. Other formats continue to open at full resolution.

Color fidelity is a separate goal. The [SDR color pipeline](color-management.md) uses sRGB as an intermediate and supports selected embedded and monitor profiles. Selected formats have opt-in [high-precision inspection](color-management.md#high-precision-inspection). General wide-gamut ICC output and physical display validation remain open.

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

- Viewing, zooming, and rotating never write back to the image. The development build keeps [Quick Edit](interface.md#quick-edit) recipes separate and exports finished media to a new file.
- Commands that act on a file require a matching selection and displayed image. Disable them while a new selection is pending. For deletion, capture the intended file, confirm with its filename, and recheck its identity before acting.
- Request recycling only. If unavailable, cancel with an explanation. Never silently switch to permanent deletion. On confirmed success, remove the item from the affected folder. If it is still selected, choose the next file, the previous file, or the empty state. Preserve any newer selection.
- Release read handles after decoding. If a file changes while open, invalidate obsolete previews and textures. Reopening a replaced file must show the new contents.

## Media coverage

| Stage | Proposed coverage | Conditions |
| --- | --- | --- |
| 0.1.26 preview | [Current format matrix](formats.md), including HEIC, AVIF, JPEG XL, GIF, APNG, WebP and additional raster formats | Still-image limits, a separate animation budget, limited SVG and merged PSD previews, and optional LibRaw or Windows camera decoding |
| Further image work | Broader vector and layered document support, camera-specific testing and [color management](color-management.md) | Validate against reference files and profiles, document limitations and measure memory costs. |
| Development build | [Local video](formats.md#local-video) through an optional mpv runtime | Validate each container, video codec, audio codec and hardware path together. See [tested combinations](verification.md#local-video-playback). |

Validate content during decoding. A recognized extension alone does not guarantee support. Keep a single capability list for the Open dialog, folder filtering, and error messages.

## Mixed media and editing

**Mixed media.** In the development build, Right moves from JPEG to MP4 in the same window. Right again stops playback and shows the PNG. The player starts on demand and initially plays muted. [Video controls](interface.md#video-playback) replace the photo footer.

**Audio.** The development build offers a [local music player](interface.md#audio-playback) with an editable session queue, album art, waveform, lyrics, equalizer and background playback. Folders and local playlists supply the queue without a library scan. Music is opt-in for mixed photo and movie browsing.

**Video tools.** Hover to preview, drag to scrub and copy or save a frame. Picture controls adjust zoom, pan, rotation and aspect ratio for the current movie. Jump to chapters, repeat a section or float the video in a compact window. Subtitle appearance and decoder preferences persist. Audio and subtitle timing adjustments apply to one video. Resume and automatic advance are optional. Verified HDR video output remains future work. The image viewer already includes linked comparison, pixel sampling and a histogram. Quick Edit covers common photo, video and audio tasks. Catalog management and plugins remain outside this preview.

## Delivery order

Several parts of stages 1–4 are already available. The exit conditions below describe work to verify before release.

| Stage | Deliverable | Exit condition |
| --- | --- | --- |
| 1. Opening path | Native window, JPEG/PNG, basic navigation, timing markers | Pass the [first milestone tests](verification.md#first-milestone) and capture the first release-build baseline. |
| 2. Interaction | GPU rendering, zoom, pan, rotation, adaptive preloading, fast traversal | Pass stale-result, memory-pressure, and interaction tests on a large folder. |
| 3. Window and controls | Custom frame, toolbar, keyboard access, fullscreen, preferences | Pass the Windows 10/11, DPI, keyboard, and monitor checks. |
| 4. Photo release | Remaining photo formats, slideshow, file actions, error recovery | Verify the published format matrix and file safety. Record performance gaps and resolve release blockers. |
| 5. Public distribution | License, dependency notices, optional file association registration and packaging | Validate both editions on clean Windows installations and review redistributable dependencies. |
| 6. Video | Mixed folders and on-demand playback in development | Demonstrate stop/seek correctness and verify the photo-only startup path is unchanged. |

The complete portable ZIP and SetupWeave installer are available for local testing. Setup offers per-user and all-users installs. UltraPXL uses the [MIT license](../LICENSE). Before publishing, verify clean machines, display configurations, longer runs, corresponding source and third-party notices.
