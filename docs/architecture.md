# Architecture and module boundaries

[Project home](../README.md) · [Product](product.md) · [Interface](interface.md) · [Verification](verification.md)

**Architecture — a modular monolith with a functional core and a Windows host.** Ship one process and one executable. Keep viewer decisions in plain Rust. The host performs I/O and owns native resources. Small typed messages connect them.

### Current 0.1 implementation

- [Core](../crates/ultrapxl-core/src/lib.rs) owns gallery navigation, natural order, viewport math, and cache limits. [Decoders](../crates/ultrapxl-image/src/lib.rs) use WIC and a Rust WebP decoder. Both crates are independent.
- [Viewer](../crates/ultrapxl-desktop/src/viewer.rs) coordinates the gallery, viewport, presentation, and generation checks. [Runtime](../crates/ultrapxl-desktop/src/runtime.rs) separates directory discovery from a single image worker. That worker owns the predicted frame so selecting the same image can reuse an in-progress decode. Explicit jumps supersede queued work. A running decode still has to pass the generation check.
- [Window](../crates/ultrapxl-desktop/src/window.rs) dispatches native messages through separate frame, action, and pointer modules. [UI](../crates/ultrapxl-desktop/src/ui.rs) owns controls, layout, and hit testing. [Rendering](../crates/ultrapxl-desktop/src/render.rs) uses a Direct2D window target and retains the displayed bitmap.
- The worker predicts one neighbor with a decoded output limit of 64 MiB or one sixty-fourth of available memory, whichever is lower. At 85% system memory load it stops predicting. A hit transfers ownership after checking file metadata. Idle timeout after four seconds or minimizing releases speculative data. The limit excludes the displayed photo, active decoders, temporary buffers, and GPU storage. Progressive detail, explicit GPU budgets, and playback are design goals below.

Opening a file, clicking Next, and pressing Right all follow the same update path. This gives each state change one owner and lets tests reproduce races by delivering events in a chosen order. Cargo boundaries prevent the core from depending on the window or a codec. Start with three workspace members. Additional crates need a concrete reason such as independent dependencies, a different platform, or a separately testable subsystem.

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
| `Wheel(anchor, delta)` | Compute anchored transform from oriented image dimensions | Invalidate the canvas. Request more detail only if needed. |
| `DecodeReady(token, frame_id, info)` | Accept only a matching, useful result | Bind the buffer to a renderable frame or release it. Schedule a repaint. |
| `DeleteRequested` | Check action availability and bind the selected source | Confirm, recheck the source, request recycling, then report success, cancellation, or failure. |

The UI projects the state. It never changes selection during paint. Shortcuts, menus, and toolbar buttons dispatch identical semantic actions. A file result carries values and identifiers, never a pointer to a window or mutable model. Dispatch completions through a queue to avoid recursive state updates from callbacks.

### Example change — add a Fit toggle

1. In `viewport.rs`, test and implement switching between Fit and actual pixels while keeping the image center stable where possible.
2. In `viewer.rs`, handle one toggle action and request a redraw. Reuse the existing detail request if the cached image is too small.
3. Bind the toolbar and keyboard to that action in `ui/`. The renderer draws the resulting transform without knowing which input produced it.

No file reader or codec needs to know about a new button. If the feature requires a second zoom formula in the toolbar, revisit the ownership boundary.

## Correctness under rapid navigation

Separate **requested selection** from **presented content**. A selected photo can be loading, showing a preview, ready at the required detail, or failed. List discovery is independent. A readable photo stays viewable even if folder access fails.

1. Assign a session ID to each Open and a monotonically increasing generation to every selection, including revisits. Tag folder results by session. Tag visible work by session, generation, source revision, and requested representation.
2. Key reusable content by source identity and revision, decode size, and pixel/color representation. Obtain file metadata off the UI thread. Never key by list index. Revalidate on replacement or explicit reload.
3. Keep the previous visible frame until a replacement is ready if doing so avoids a flash. Indicate loading, keep its label accurate, and disable file actions. Remove the old frame on terminal failure. A delayed result cannot replace a newer selection or downgrade a sharp image to a preview.
4. Cancellation saves work. The acceptance check ensures correctness even for non-interruptible decoders. Speculative completions may fill the budgeted cache but cannot change the visible frame. A cache hit is bound to the current request through the same acceptance path.

**Example.** A → B → A creates generations 1, 2, 3. A full image for 3 arrives first. The preview for 3, the error for 2, and the completion for 1 arrive later. The full image for 3 remains visible. All discarded buffers and reservations are released. [Test this sequence directly](verification.md#deterministic-core-tests).

## Scheduling and memory

- **Window thread.** Pump messages, apply actions, lay out controls, submit bounded uploads, draw, and present. No synchronous decoding, directory walks, waits on workers, or blocking queue sends. Offload potentially slow shell work to a suitable apartment or use asynchronous shell operations.
- **Sequential navigation.** Decode completion alone never unlocks another arrow step. Wait for a successful draw of the selected image or its error. Keep discrete taps in order, then use a short one-shot timer between queued steps. Ignore auto-repeats until the current frame has been drawn for at least 65 ms. This bounds repeat speed without leaving queued repeats after release. A fresh Open, Home, End or direct wheel jump clears pending taps.
- **Large folders.** Run enumeration and the core's pure ordering function on a worker. Hand off an immutable sorted snapshot with an identity-to-index lookup. The window thread validates the session and swaps the snapshot without sorting or walking the whole folder. Use native path types throughout, including non-UTF-8 paths.
- **Handoff.** Place owned buffers in a bounded result queue, wake the window once per pending batch, and drain within a frame budget. Use a separate reliable path for control outcomes. Drop stale or speculative data first. Never lose the latest visible request when backpressure clears.
- **Memory.** Account separately for CPU buffers, in-flight allocations, temporary staging, and GPU resources. Reserve before allocating. Include stride padding and decoder scratch estimates. Use checked arithmetic and hard per-image limits, including animation frame count and total work. Choose scaled decode where supported or return a clear size error.
- **Adaptive policy.** Start conservatively, measure available memory and pressure, and adjust soft budgets below hard ceilings. Pin the visible representation. Evict distant or least recently used speculative entries first, shrink on minimize, and retry at reduced detail on pressure. Never allocate a percentage of the user's 48 GB up front.
- **Shutdown.** Close intake, invalidate the session, cancel work, wake blocked workers, and release resources on their owning threads. Ensure workers can exit without the UI draining completions. Tear down the window without waiting on a hung file read in its callback. Verify process exit in tests.

## Windows and rendering

Start by evaluating `windows-rs`, Win32, and Direct2D backed by Direct3D 11/DXGI. Measure initialization, upload, and present separately. Compare Windows Imaging Component (WIC) with dedicated JPEG/PNG decoders using the same fixtures. Select backends based on measured speed, visual fidelity, licensing, and deployment costs.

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
