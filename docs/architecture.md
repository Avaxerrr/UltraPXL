# Architecture and module boundaries

[Project home](../README.md) · [Product](product.md) · [Interface](interface.md) · [Verification](verification.md)

**Architecture — a modular monolith with a functional core and a Windows host.** Ship one process and one executable. Keep viewer decisions in plain Rust. The host performs I/O and owns native resources. Small typed messages connect them.

### Current 0.1.6 implementation

- [Core](../crates/ultrapxl-core/src/lib.rs) owns gallery navigation, natural order, viewport math, and cache limits. The [decoding engine](../crates/ultrapxl-image/src/engine.rs) dispatches to Rust JPEG, PNG and WebP codecs or Windows Imaging Component (WIC). Both crates are independent.
- [Viewer](../crates/ultrapxl-desktop/src/viewer.rs) coordinates the gallery, viewport, presentation, and generation checks. [Runtime](../crates/ultrapxl-desktop/src/runtime.rs) separates directory discovery from [photo scheduling](../crates/ultrapxl-desktop/src/runtime/photos.rs). One worker handles selections. Two others can decode predicted neighbors. Each owns its decoder. A selection matching work in flight reuses the result. An unrelated selection can proceed while prediction is busy. The scheduler lock covers bookkeeping and never wraps a file read or decode.
- [Window](../crates/ultrapxl-desktop/src/window.rs) dispatches native messages through separate frame, action, and pointer modules. [UI](../crates/ultrapxl-desktop/src/ui.rs) owns controls, layout, and hit testing. [Rendering](../crates/ultrapxl-desktop/src/render.rs) uses a Direct2D device context on a [DXGI swap chain](../crates/ultrapxl-desktop/src/render/flip.rs) when available. A Direct2D window target remains the fallback.
- The folder worker checks once whether all filenames share the same byte offset. If so, the natural comparator can use those suffixes directly. Irregular paths use the general comparator. Both handle numeric runs, ASCII case and native path tie breakers identically. A binary search locates the exact opened path for the first prediction. The gallery still handles spelling differences and missing entries.
- On open, the folder worker shares the next path through a one-time cell. If that path is known when the first decode finishes, its worker can start prediction while the UI finishes graphics setup. Otherwise the UI starts prediction after it receives both results. A generation check prevents a late hint from undoing cancellation or a direction change. For a single step within 350 ms of the first successful draw, predict up to two ahead, giving the nearer file first access to memory. Longer pauses use one neighbor. Zooming from Fit or selecting actual pixels releases the back and second frames. On a cold miss, defer new predictions until the selected photo loads. A queued reversal changes direction. File identity checks use creation time, modification time and encoded length on delivery. The UI also checks the selection generation.
- [Cache policy](../crates/ultrapxl-core/src/cache.rs) limits speculative output to 1/64 of available physical memory with a 224 MiB ceiling. At 75% memory load the ceiling falls to 64 MiB. At 85% prediction stops. An unavailable reading gives a 32 MiB fallback. A second prediction requires at least 64 MiB of budget. All decoders reserve exact BGRA bytes before output allocation. Outstanding speculative reservations, ready pixels and the previous photo share this budget. A promoted selection, codec internals, temporary orientation buffers, the displayed frame and GPU resources are separate.
- The previous image is shared by reference. For ordinary photos it is retained only when the speculative total fits in 64 MiB. A previous image over 64 MiB can use spare budget for a quick reversal. After one second idle, release history and narrow prediction to one file. After four seconds or on minimize, discard predictions. Non-interruptible decodes may finish in the background. Their obsolete results cannot repopulate a discarded plan.

Opening a file, clicking Next, and pressing Right all follow the same update path. This gives each state change one owner and lets tests reproduce races by delivering events in a chosen order. Cargo boundaries prevent the core from depending on the window or a codec. Start with three workspace members. Additional crates need a concrete reason such as independent dependencies, a different platform, or a separately testable subsystem.

## Decoding engine

Each worker owns one decoder. The engine reads the signature, applies a format policy and returns one oriented, tightly packed BGRA8 image. A request reserves the exact output size before allocating the frame. If a specialized codec declines or fails, its buffers drop before WIC retries on the same file handle. The fallback can reuse only an identical approved shape. Cancellation and budget rejection end the request. No fallback bypasses those decisions.

| Path | When used | Resource behavior |
| --- | --- | --- |
| [JPEG](../crates/ultrapxl-image/src/jpeg.rs) | Strict [zune-jpeg](https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg) decoding for three-component YCbCr files with supported sampling, a readable header in the first 64 KiB and at most 16 MiB of encoded data | Probe before loading the file. Write straight to BGRA. The compressed copy lasts for one decode and is separate from the speculative pixel budget. The codec polls the cancellation token. |
| [PNG](../crates/ultrapxl-image/src/png.rs) | Static non-interlaced 8-bit images of at least one million pixels. Minimum file bytes per pixel are 0.5 for RGB, grayscale and indexed files, 1 for grayscale with alpha and 1.5 for RGBA. | The [PNG reader](https://docs.rs/png/0.18.1/png/struct.Reader.html) streams rows into the final buffer. Check cancellation every 32 rows. The [decoder limit](https://docs.rs/png/0.18.1/png/struct.Decoder.html#method.set_limits) is 8 MiB for its tracked intermediate allocations. Highly compressible images usually benefit from WIC. |
| [WebP](../crates/ultrapxl-image/src/webp.rs) | RIFF WebP content, independent of Windows extensions | Decode through image-webp. Expand opaque RGB backwards in groups of four pixels or premultiply RGBA in place. |
| [WIC](../crates/ultrapxl-image/src/wic.rs) | Remaining formats, unsupported variants, and JPEG or PNG requiring a quarter-turn transpose | Use [CopyPixels](https://learn.microsoft.com/en-us/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels) on the worker. Transposed reads poll between bands. A single native decode or WebP call may run to completion. |

A new selection cancels the previous foreground token. Removing a prediction from the active plan cancels its token unless it became the selection. Active reservations stay charged until work exits. Returning to a canceled prediction permits a retry after it exits. Generation and file revision checks still control delivery. Cancellation saves work and never changes tap ordering or the held-key interval.

## Full-resolution inspection

The viewer holds the oriented, full-resolution CPU image for the selected photo. Direct2D also keeps a bitmap for drawing. Fit changes the destination rectangle. Zoom, pan, and manual rotation reuse the bitmap while the device remains available. The CPU image supports full-size clipboard output and recovery if the graphics device is lost.

These implementation choices preserve full-resolution inspection.

- **Decoder.** Each photo worker lazily initializes one thread-bound WIC factory. Per-file codecs and handles end with the decode. For EXIF orientations 5–8, the WIC path reads up to 16 rows at a time and [transposes the pixels](../crates/ultrapxl-image/src/orientation.rs) into the final buffer. The extra row buffer is at most 1 MiB. Fixed spans let the compiler unroll the transpose. Partial bands use their actual row count. Codec-internal memory is separate. WebP provides a whole frame and still needs a second buffer for those orientations.
- **Scheduling.** One listing slot and one foreground photo slot hold the latest valid outcomes. A new selection discards unread obsolete frames. Both slots share a wake-up. The viewer suppresses prediction while minimized, even when a decode finishes late. A repeat prediction reuses the decoded neighbor after checking revision and budget.
- **Retiring pixels.** When the last reference to an outgoing frame or history entry holds at least 8 MiB, offer it to the directory worker for release. It has one pending slot. A new scan supersedes an unprocessed release and releases never replace scans. Small buffers and a full slot fall back to ordinary reference counting. A pending release can briefly overlap new allocations.
- **Presentation.** Start decoding before device setup. The first paint checks for completed work after creating the render target, so a decoded image can replace a pending placeholder in the same paint. A generation change updates the native title once. While an image remains on screen, defer requesting a progress repaint up to 75 ms. Worker completion repaints immediately. Other invalidations, including pointer activity and resizes, still paint normally. Windows presentation remains synchronized.
- **Renderer.** Use a hardware D3D11 device, two opaque BGRA display buffers and [DXGI flip discard](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/for-best-performance--use-dxgi-flip-model). Redraw the whole window, end the Direct2D pass and call [Present](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present) with sync interval one. Limit queued frames to one. On resize, detach the old buffer, resize and bind the new buffer. The brush and photo stay on the same device. On initialization failure or a graphics reset, use a synchronized Direct2D window target for the rest of the session and rebuild from the retained CPU image.
- **Texture updates.** For a different photo with identical dimensions, overwrite every pixel before assigning the new generation. On the flip path, replace the texture for transfers of 16 MiB or larger to avoid retaining large driver upload buffers. The threshold uses decoded BGRA size. The fallback retains its previous reuse policy. Repainting the same photo skips the upload on either path.
- **Copy.** Write oriented pixels directly into the Windows clipboard allocation. Preserve the white background for transparency and avoid an intermediate full-size bitmap.

[Local benchmarks](verification.md#benchmark-mode) measure worker wait and draw submission separately. Keeping the CPU image costs memory but makes copying and device recovery independent of whether the original file is still accessible. Revisit that decision only after testing those cases and measuring shared graphics memory. Reduced-resolution decoding of the selected image remains deferred.

## Dependency rules

Arrows show allowed **compile-time dependencies** between project crates. Decoding and presentation run in the same process on different threads.

```mermaid
flowchart LR
    host["ultrapxl-desktop<br/>Windows executable"] --> core["ultrapxl-core<br/>State, actions, policies"]
    host --> image["ultrapxl-image<br/>Still and animated decoders"]
    image -->|media contracts only| core
```

| Owner | Owns | Keep out |
| --- | --- | --- |
| `ultrapxl-core` | Selection, folder order, navigation, viewport math, command availability, cache policy, typed requests and outcomes | Windows APIs, file access, codecs, wall clock, threads, GPU handles, pixel buffers in viewer state |
| `ultrapxl-image` | Decoder registry, metadata, orientation extraction, scaled and full decode, format-specific safety checks, output pixel buffers | Window state, navigation, global caches, GPU uploads, direct UI callbacks |
| `ultrapxl-desktop` | Composition, message loop, native frame, file and shell adapters, worker scheduling, settings persistence, cache storage, rendering | Duplicate navigation, selection, zoom, and eviction rules |

The core exports a narrow `media` module for shared value types such as source identity, requested size, pixel format, orientation, and error kind. It never imports an adapter. Keep the decoder dependent only on these types. Enforce crate edges through manifests and check module-level conventions in review. Extract a contracts crate only if independent backends make that worthwhile.

## Proposed source map

This is a placement guide for implementation. Create files as behavior arrives. Each leaf under `src/` stands for a Rust module or a file. Configure the desktop package to produce `UltraPXL.exe`. Keep workspace members private to the repository with Cargo's `publish = false` until there is a reason to publish a package.

```text
Cargo.toml                       workspace and release profiles
crates/
  ultrapxl-core/src/
    lib.rs                       small public surface
    viewer.rs                    route actions and compose transitions
    navigation.rs                folder order, selection, pending movement
    viewport.rs                  fit, actual size, anchor, pan, rotation
    loading.rs                   request generations and quality upgrades
    cache.rs                     byte budgets, admission and eviction policy
    media.rs                     plain media types and failure categories
  ultrapxl-image/src/
    lib.rs                       supported formats and decode entry point
    limits.rs                    checked dimensions, strides, frame limits
    jpeg.rs, png.rs              adapters as required by decoder choice
  ultrapxl-desktop/src/
    main.rs                      construct dependencies and run the host
    runtime/                     event dispatch, workers, job and buffer ownership
    platform/                    Win32 window, input, DPI, shell, accessibility
    ui/                          layout, command bindings, theme, toolbar
    render/                      device, upload, textures, draw and present
    storage/                     directory reads, file identity, local preferences
    metrics.rs                   optional local performance markers
```

Keep fields private to the module that maintains their invariants. Use functions for calculations, enums for a fixed set of actions and outcomes, and traits where implementations actually vary. Avoid an application-wide service locator, shared mutable viewer singleton, generic event bus, or a miscellaneous `utils.rs`. Pass the smallest inputs required. Split a file when it acquires a second independent responsibility.

## The update path

Only the window thread updates the viewer model. Its synchronous operation is conceptually `update(state, action) -> effects`. It may mutate exclusively owned state. Given the same state and action sequence, it should produce the same transitions and effects. Supply elapsed time, pressure signals, and worker outcomes explicitly.

```mermaid
flowchart TD
    input["Key, click, drop or completion"] --> action["Typed action"]
    action --> update["Core update"]
    update --> view["Read-only view model"]
    view --> render["Layout and draw"]
    update --> effect["Requested work"]
    effect --> host["Host dispatch"]
    host --> worker["File or decoder worker"]
    worker -->|queued result| action
```

| Input | Core decision | Host effect or result |
| --- | --- | --- |
| `Open(path)` | Start a new folder session, clear pending moves, select the requested file | Prioritize visible decode. Start directory discovery independently. |
| `Navigate(+1)` | Move in the current order, or accumulate pending intent | Reuse a matching ready frame, otherwise request the new target. Cancel obsolete work. |
| `Wheel(anchor, delta)` | Compute anchored transform from oriented image dimensions | Invalidate the canvas and reuse the current bitmap. |
| `DecodeReady(token, frame_id, info)` | Accept only a matching, useful result | Bind the buffer to a renderable frame or release it. Schedule a repaint. |
| `DeleteRequested` | Check action availability and bind the selected source | Confirm, recheck the source, request recycling, then report success, cancellation, or failure. |

The UI projects the state. It never changes selection during paint. Shortcuts, menus, and toolbar buttons dispatch identical semantic actions. A file result carries values and identifiers, never a pointer to a window or mutable model. Dispatch completions through a queue to avoid recursive state updates from callbacks.

### Example change — add a Fit toggle

1. In `viewport.rs`, test and implement switching between Fit and actual pixels while keeping the image center stable where possible.
2. In `viewer.rs`, handle one toggle action and request a redraw using the loaded image.
3. Bind the toolbar and keyboard to that action in `ui/`. The renderer draws the resulting transform without knowing which input produced it.

No file reader or codec needs to know about a new button. If the feature requires a second zoom formula in the toolbar, revisit the ownership boundary.

## Correctness under rapid navigation

Separate **requested selection** from **presented content**. A selected photo can be loading, ready at full resolution, or failed. List discovery is independent. A readable photo stays viewable even if folder access fails. Preview cases below describe safeguards for a future experiment.

1. Assign a session ID to each Open and a monotonically increasing generation to every selection, including revisits. Tag folder results by session. Tag visible work by session, generation, source revision, and requested representation.
2. Key reusable content by source identity and revision, decode size, and pixel/color representation. Obtain file metadata off the UI thread. Never key by list index. Revalidate on replacement or explicit reload.
3. Keep the previous visible frame until a replacement is ready if doing so avoids a flash. Indicate loading, keep its label accurate, and disable file actions. Remove the old frame on terminal failure. A delayed result cannot replace a newer selection or downgrade a sharp image to a preview.
4. Cancellation saves work. The acceptance check ensures correctness even for non-interruptible decoders. Speculative completions may fill the budgeted cache but cannot change the visible frame. A cache hit is bound to the current request through the same acceptance path.

**Example.** A → B → A creates generations 1, 2, 3. A full image for 3 arrives first. The preview for 3, the error for 2, and the completion for 1 arrive later. The full image for 3 remains visible. All discarded buffers and reservations are released. [Test this sequence directly](verification.md#deterministic-core-tests).

## Scheduling and memory

- **Window thread.** Pump messages, apply actions, lay out controls, submit bounded uploads, draw, and present. No synchronous decoding, directory walks, waits on workers, or blocking queue sends. Offload potentially slow shell work to a suitable apartment or use asynchronous shell operations.
- **Sequential navigation.** Decode completion alone never unlocks another arrow step. Wait for a successful draw of the selected image or its error. Keep discrete taps in order, then use a short one-shot timer between queued steps. The first native repeat starts a [one-shot timer sequence](../crates/ultrapxl-desktop/src/window/hold.rs). Recheck the elapsed time since the first successful draw, using the saved 65, 100 or 150 ms interval. Release cancels further repeats. Loading and idle windows need no repeat polling. A fresh Open, Home, End or direct wheel jump clears pending taps.
- **Large folders.** Run enumeration and the core's pure ordering function on a worker. Hand off an immutable sorted snapshot with an identity-to-index lookup. The window thread validates the session and swaps the snapshot without sorting or walking the whole folder. Use native path types throughout, including non-UTF-8 paths.
- **Handoff.** Place owned buffers in a bounded result queue, wake the window once per pending batch, and drain within a frame budget. Use a separate reliable path for control outcomes. Drop stale or speculative data first. Never lose the latest visible request when backpressure clears.
- **Memory.** Reserve before allocating. Include stride padding and decoder scratch estimates. Use checked arithmetic and hard per-image limits. If a selected image exceeds a limit or cannot be allocated, explain the failure and keep navigation available.
- **Adaptive policy.** Preserve the selected image at full resolution. Reduce or stop prediction under pressure and release unused preloads on idle or minimize. Never silently lower visible detail to meet a cache budget. Avoid forcing working-set trims that can move the cost to the next interaction.
- **Shutdown.** Close intake, invalidate the session, cancel work, wake blocked workers, and release resources on their owning threads. Ensure workers can exit without the UI draining completions. Tear down the window without waiting on a hung file read in its callback. Verify process exit in tests.

## Windows and rendering

Keep the Win32, Direct2D and Direct3D 11/DXGI integration in the Windows host. Measure initialization, upload, and present separately. Compare Windows Imaging Component (WIC) with dedicated JPEG/PNG decoders using the same fixtures. Select backends based on measured speed, visual fidelity, licensing, and deployment costs.

Keep device resources inside `render`. Define dimensions, stride, channel order, alpha mode, color assumptions, and orientation at the decoder boundary. Apply EXIF exactly once. Compute layout in logical units and the photo transform in physical pixels. Derive pointer hit tests from the same transform used to draw.

Redraw only after invalidation or when a timed frame is due. Cache textures across pan and zoom. Avoid repeatedly uploading an unchanged image. If device resources are lost, rebuild them from retained CPU data or request a new decode, preserving selection and viewport. Provide an actionable error if rendering cannot recover.

Keep unsafe Rust in small platform or codec adapters, with documented safety invariants for pointer lifetime, thread affinity, buffer length, and cleanup. Use owning wrappers for handles, COM initialization, and callback registration. Keep the core free of unsafe code. Translate native errors to a stable category and optional local diagnostic detail.

## Extending without rewiring

| Change | Expected edit surface | Proof |
| --- | --- | --- |
| Add a still format | Decoder adapter, capability list, fixtures | Opens and browses via existing commands. No window branch for the extension. |
| Add a shortcut | Input mapping or command binding | Matches the existing command and disabled state. |
| Change prefetch distance | Core policy and policy tests | No decoder or renderer edit. |
| Replace renderer | Host rendering adapter and startup wiring | Same viewport and selection tests pass. |
| Add video later | Playback adapter, media-specific commands and toolbar, timed presentation | Switching files ends sound and discards late frames. Photo-only startup initializes no playback services. |

Keep a future playback clock, seeking, audio synchronization, and bounded frame queue inside the playback subsystem. The core owns play intent and selected source. The renderer consumes the current frame. Leave room for GPU-backed video surfaces without forcing every frame through a CPU image buffer. Evaluate Media Foundation, FFmpeg, and libmpv when the mixed-media milestone begins. Avoid speculative plugin APIs now.

## Review rules

1. Identify the owner of each new piece of mutable state. A command has one implementation.
2. Check the dependency direction, thread ownership, cancellation path, memory cost, and failure behavior.
3. Add a deterministic test for changed policy and an adapter test for new platform behavior.
4. For changes to startup, navigation, or rendering, attach comparable measurements. Explain trade-offs and update these documents when a boundary changes.
