# Tests and performance

[Project home](../README.md) · [Product](product.md) · [Interface](interface.md) · [Architecture](architecture.md)

**Status — preview validation.** The 0.1 workspace covers navigation, sorting, zoom, rotation, image decoding, control geometry, cache pressure, asynchronous navigation, missing files, and stale completions. Run the [development checks](../README.md#development-checks) on Windows. A deliberate malformed JPEG test can print a decoder diagnostic even when the test passes.

Manual checks on the development machine covered a 3840 × 2400 JPEG, a four-photo folder, keyboard navigation, rotation, actual pixels, fullscreen, slideshow advancement, and exit. Launch latency, frame pacing at 180 Hz, and empty-window memory targets remain unmeasured.

## 0.1.1 memory and navigation regression check

Both release builds started at the first file of the same 16-JPEG folder made from Windows wallpapers. Run the slideshow to the end, leave the window open, and sample the dedicated process using the Windows `WorkingSetPrivate` performance counter. Report values in MiB (bytes divided by 1,048,576). This compares resident private pages after browsing. It does not measure the peak, graphics memory or total allocations.

| State | 0.1.0 | 0.1.1 |
| --- | ---: | ---: |
| Settled on photo 16 | 479.3 MiB | 95.2 MiB |
| Back on photo 15 with the previous neighbor ready | — | 130.4 MiB |
| Same photo after the four-second timeout | — | 95.2 MiB |

This is one local comparison. File dimensions, decoder scratch space, and graphics drivers affect the results. A 3840 × 2400 BGRA frame alone takes about 35.2 MiB.

The [viewer tests](../crates/ultrapxl-desktop/src/viewer/tests.rs) exercise actual workers and simulated draw completions. They inject repeats during decode, between completion and presentation, and after presentation in both directions. Separate cases preserve a sequence of early right and left taps, clear queued taps on a new open, and advance after a failed frame. For a manual check, hold Right in a folder of numbered images, watch the image content and position, and release. The selected image can finish loading. No backlog of auto-repeats should keep moving the selection.

## First milestone

Run these scenarios with a release build. Use synthetic fixtures or files we have permission to redistribute. Keep personal photo libraries out of source control.

| Scenario | Pass condition |
| --- | --- |
| Launch with a local JPEG in a large folder | The correct oriented picture appears while a controlled directory scan is still blocked. The window accepts input. |
| Drop a transparent PNG | Alpha edges look correct over both canvases. Zoom reaches true 100% without distortion. |
| Launch with a truncated file | The process stays alive, identifies the file, and opens another without a restart. |
| Force A → B → A completions out of order | Only the newest applicable result can change the display. No stale error or quality downgrade appears. |
| Close during an active decode | No callback touches a destroyed window. Workers release files and the process exits. |
| Record a baseline | Capture launch, decode, first visible photo, final detail, peak memory, and settled idle activity. Include build and fixture details. |

## Deterministic core tests

Drive the core with explicit actions and collect effects. Use fake source revisions, a manual clock, a controlled completion queue, and byte counts instead of real textures. No sleeps, real file system, native window, or graphics driver are needed for these tests.

| Policy | Cases and invariants |
| --- | --- |
| Selection | Empty, single, and large folders. Natural order with numbers, Unicode, and case differences. Boundary keys never select an invalid index. Late listings from a prior folder do nothing. |
| Out-of-order work | Open A₁, request B₂, then A₃. Deliver full A₃, preview A₃, failure B₂, then A₁. Keep full A₃. Repeat with replaced source revision and cancellations. Verify released reservations in the host test. |
| Viewport | Random positive image and viewport dimensions. Fit preserves aspect ratio and bounds. Four quarter-turns restore orientation. Zoom then inverse zoom preserves the anchor within rounding tolerance when unclamped. |
| Cache | Tiny budgets, huge items, duplicate requests, rapid direction changes, pressure while minimized. Stay within admitted reservations, preserve the visible frame, and reconsider deferred work when capacity returns. |
| File safety | Change selection or replace the file during confirmation. A stale request cannot recycle the replacement. Cancellation and failure leave the list intact. |
| Slideshow | Advance a fake clock across pause, resume, end of folder, and all-corrupt input. Never spin or schedule an unbounded retry. |

## Adapter and integration coverage

1. **Images.** Use fixtures for all eight EXIF orientations, odd widths and padded strides, alpha edges, very large dimensions, broken headers, and truncated streams. Compare oriented dimensions and selected pixels to known values. Allow documented tolerances for lossy formats. Check that viewing and rotation preserve file bytes.
2. **Runtime.** Inject a blocked listing, a slow non-cancellable codec, failed uploads, memory pressure, a saturated result queue, and a window close. Check final selection, resource release, no UI blocking, and no late presentation. Repeat quick reversals through a 10,000-entry folder.
3. **Renderer.** Check fit, 100%, zoom, pan, rotation, resizes, and device recreation. Compare geometry first. Use tolerances for sampled colors across GPUs. Verify panning an unchanged image causes no additional decode or full upload.
4. **Windows shell.** Test Explorer paths with spaces, Unicode, long names, removable and unavailable storage. Exercise copy, properties, print cancellation, recycle success, cancellation, and unavailable recycling. Use throwaway test files and a fake shell for routine automated deletion tests.
5. **Interface.** On Windows 10 and 11 x64, test 100%, 150%, and 200% scaling, mixed-DPI monitors, taskbar edges, maximize/restore, drag-resize, Snap, fullscreen, keyboard-only navigation, Narrator, high contrast, and reduced motion. Check every behavior in the [frame contract](interface.md#custom-frame-contract).
6. **Later playback.** Seek repeatedly, change files mid-seek, and exit fullscreen while playing. No stale audio or frames may survive. A photo-only launch must not initialize a playback backend.

## Performance targets

The reference machine has a **Ryzen 7 7700, RTX 4070, 48 GB RAM, and a 2560 × 1440 display at 180 Hz**. Record the actual storage device, Windows build, display scaling, driver, active refresh rate, and power mode. Include a lower-spec integrated-GPU machine before release.

The original goals are ambitious. Start with a fixed local 12 MP JPEG in Fit mode as the proposed reference input. Report large PNG, 48 MP photo, animation, removable storage, and network cases separately. Do not average them together.

| Metric | Initial target | Definition |
| --- | --- | --- |
| Cold launch | Under 150 ms | Process creation to first presented frame containing the selected image after a documented cold start. Record whether a preview was used. |
| Warm launch | Under 50 ms | Same endpoints in a fresh process with warmed file and OS caches. |
| Preloaded navigation | Under 16 ms | Accepted navigation input to first presented frame of the new, GPU-ready photo. Report CPU-cache hits and misses separately. |
| Pan and zoom | Aim for display refresh | At 180 Hz one refresh is about 5.56 ms. Measure frame intervals and missed refreshes during sustained interaction. |
| Static idle | Near-zero CPU | After work settles, observe 60 seconds of a static image. No continuous rendering or polling loop. |
| Memory | Explore under 25 MiB base | Report empty-window private memory separately from decoded buffers, peak working set, and graphics allocations. Flag sustained growth after repeated cycles. |
| Binary size | Explore under 10 MB | Record the optimized executable and separately the total runtime payload. Reassess after codec selection. |

### Measurement protocol

- Use an external launch timestamp and presentation tracing where available. Keep internal markers for window creation, header read, decode completion, GPU upload, and presentation. Record a second timestamp for the required final detail. An empty canvas never counts. Label a CPU-side present submission as a proxy if true display timing is unavailable.
- Record fixture dimensions, file size, format, folder count, cache state, and code revision. Report first-run setup separately. For cold runs document how cold conditions were established. If unknown, label the run uncontrolled.
- Use at least 30 warm launches and 100 cached transitions for an initial comparison. Report sample count, median, p95, and worst case. List individual cold runs when samples are sparse. Investigate long pauses even if the median passes.
- Compare to the classic Windows viewer and Microsoft Photos where installed under equivalent conditions. Keep metrics local and opt-in. Avoid file paths and user image data in shared results.

## Automation once code exists

Run formatting, Clippy, workspace tests, and a release build on Windows for each change. Run portable core tests separately. Inspect the Cargo dependency graph for forbidden edges and keep the core free of native dependencies. Use controlled hardware for performance comparisons. Shared CI timings can flag trends but cannot certify 180 Hz performance.

Reject a change that risks file loss, shows obsolete content, blocks the window on I/O, or leaks resources under repeated navigation. Review timing and size targets against recorded baselines before turning them into hard release limits.
