# Architecture and module boundaries

[Project home](../README.md) · [Product](product.md) · [Interface](interface.md) · [Verification](verification.md)

**Architecture — a modular monolith with a functional core and a Windows host.** Ship one executable, with optional camera and video runtimes. Keep viewer decisions in plain Rust. The host performs I/O and owns native resources. Small typed messages connect them.

## Current implementation

- [Core](../crates/ultrapxl-core/src/lib.rs) owns gallery navigation, natural order, viewport math, and cache limits. The [decoding engine](../crates/ultrapxl-image/src/engine.rs) dispatches to dedicated Rust codecs or Windows Imaging Component (WIC). Both crates are independent.
- [Viewer](../crates/ultrapxl-desktop/src/viewer.rs) coordinates the gallery, viewport, presentation, and generation checks. [Runtime](../crates/ultrapxl-desktop/src/runtime.rs) separates directory discovery from [photo scheduling](../crates/ultrapxl-desktop/src/runtime/photos.rs). One worker handles selections. Two others can decode predicted neighbors. Each owns its decoder. A selection matching work in flight reuses the result. An unrelated selection can proceed while prediction is busy. The scheduler lock covers bookkeeping and never wraps a file read or decode.
- [Window](../crates/ultrapxl-desktop/src/window.rs) dispatches native messages through separate frame, action, and pointer modules. [UI](../crates/ultrapxl-desktop/src/ui.rs) owns controls, layout, and hit testing. [Rendering](../crates/ultrapxl-desktop/src/render.rs) uses a Direct2D device context on a [DXGI swap chain](../crates/ultrapxl-desktop/src/render/flip.rs) when available. A Direct2D window target remains the fallback.
- The folder worker checks once whether all filenames share the same byte offset. If so, the natural comparator can use those suffixes directly. Irregular paths use the general comparator. Both handle numeric runs, ASCII case and native path tie breakers identically. A binary search locates the exact opened path for the first prediction. The gallery still handles spelling differences and missing entries.
- On open, the folder worker shares the next path through a one-time cell. If that path is known when the first decode finishes, its worker can start prediction while the UI finishes graphics setup. Otherwise the UI starts prediction after it receives both results. A generation check prevents a late hint from undoing cancellation or a direction change. For a single step within 350 ms of the first successful draw, predict up to two ahead, giving the nearer file first access to memory. Longer pauses use one neighbor. Zooming from Fit or selecting actual pixels releases the back and second frames. On a cold miss, defer new predictions until the selected photo loads. A queued reversal changes direction. The [file revision](../crates/ultrapxl-desktop/src/runtime/files.rs) uses size, creation and write times, plus the volume serial, file index and change time when available. Workers recheck the revision before delivering decoded pixels. The UI also checks the selection generation.
- [Cache policy](../crates/ultrapxl-core/src/cache.rs) limits speculative output to 1/64 of available physical memory with a 224 MiB ceiling. At 75% memory load the ceiling falls to 64 MiB. At 85% prediction stops. An unavailable reading gives a 32 MiB fallback. A second prediction requires at least 64 MiB of budget. Regular predictions reserve the decoded BGRA size. The nearest local camera JPEG reserves its 32 MiB output ceiling up front, then counts its actual decoded bytes. This prediction requires a budget above 64 MiB and enabled camera previews. The worker can start it while the selected RAW develops. A free prediction worker can take the selection, check the preview revision and publish the temporary frame while the foreground worker finishes a canceled decode. The worker returns that selection to the foreground queue only if it is still current. Moving the request across this handoff keeps the final frame from arriving before its preview. It cannot satisfy a final frame request. Outstanding speculative reservations, ready pixels and the previous photo share this budget. A promoted selection, codec internals, temporary orientation buffers, the displayed frame and GPU resources are separate.
- The previous image is shared by reference. For ordinary photos it is retained only when the speculative total fits in 64 MiB. A previous image over 64 MiB can use spare budget for a quick reversal. After one second idle, release history and narrow prediction to one file. After four seconds or on minimize, discard predictions. Non-interruptible decodes may finish in the background. Their obsolete results cannot repopulate a discarded plan.

Opening a file, clicking Next, and pressing Right all follow the same update path. This gives each state change one owner and lets tests reproduce races by delivering events in a chosen order. Cargo boundaries prevent the core from depending on the window or a codec. Start with three workspace members. Additional crates need a concrete reason such as independent dependencies, a different platform, or a separately testable subsystem.

## Folder changes and file actions

The [directory watcher](../crates/ultrapxl-desktop/src/runtime/watch.rs) subscribes to the current local fixed-drive folder before enumeration. It waits on Windows handles without polling. A 175 ms quiet period combines editor saves. A continuous burst can request a refresh roughly once a second. The folder worker builds a complete snapshot in the chosen sort order. Size and date come from directory entries. A failed scan leaves the gallery intact.

The viewer finishes presenting the selection before scheduling a refresh. It discards obsolete sessions and requests another snapshot if navigation overtook the scan. The gallery keeps a matching name or follows a verified rename within the folder. When the selected file disappears it prefers the old next neighbor, then the previous one. A changed file at the same path gets a fresh generation. Use **F2** for removable drives, network locations or an unavailable subscription.

Preloads and neighboring thumbnails skip UNC paths, mapped network drives, reparse points, offline placeholders and files marked for recall. They also skip EXR and HDR due to floating-point decoder workspace. The selected file can still be opened explicitly.

Recycling requires a regular local file with a known identity. The viewer checks it before and after confirmation. A [shell progress sink](../crates/ultrapxl-desktop/src/shell/recycle.rs) checks again immediately before deletion and cancels if Windows omits the recycling flag. Windows owns the operation. Keep shell warnings visible and cancel any permanent deletion prompt.

## Decoding engine

UltraPXL owns the selection, memory limits, cancellation, orientation and pixel conversion around existing codecs. Implementing JPEG or PNG decoding algorithms from scratch would add a maintenance burden. The [codec experiments](verification.md#desktop-results-for-016) measured speed and pixel differences against WIC to decide which files benefit from a dedicated Rust path.

Each worker owns one decoder. The engine reads the signature, applies a format policy and returns one oriented image. Each request reserves the expanded BGRA8 size before allocating pixels. When a JPEG or PNG adapter requests fallback, its buffers drop before WIC retries on the same file handle. WebP uses a dedicated decoder and returns errors directly. The fallback can reuse only an identical approved shape. Cancellation and budget rejection end the request. No fallback bypasses those decisions.

`Decoder::decode_for_display` returns a [Frame](../crates/ultrapxl-image/src/frame.rs). A frame normally owns the original premultiplied BGRA8 buffer. Above 384 MiB of expanded pixels, the following decoders can retain opaque 8-bit samples directly when orientation is identity, no embedded color conversion is needed and the file is outside the animation path.

- WIC reads native gray or BGR rows from JPEG, PNG, TIFF or BMP in sequential bands of at most 4 MiB.
- The Rust PNG path appends grayscale or RGB rows in file order after expansion by the PNG decoder.

This preserves every sample. The ordinary decoder API still returns a contiguous BGRA8 `Image`. Memory admission, prediction and history use `bgra_len()` even when `storage_len()` is smaller. A large grayscale frame cannot enter the prediction cache just because it fits after packing.

| Path | When used | Resource behavior |
| --- | --- | --- |
| [JPEG](../crates/ultrapxl-image/src/jpeg.rs) | Strict [zune-jpeg](https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg) decoding for three-component YCbCr files with supported sampling, a readable header in the first 64 KiB and at most 16 MiB of encoded data | Probe before loading the file. Write straight to BGRA. The compressed copy lasts for one decode and is separate from the speculative pixel budget. The codec polls the cancellation token. |
| [PNG](../crates/ultrapxl-image/src/png.rs) | Static 16-bit PNGs, plus non-interlaced 8-bit images of at least one million pixels. For the 8-bit path, minimum file bytes per pixel are 0.5 for RGB, grayscale and indexed files, 1 for grayscale with alpha and 1.5 for RGBA. | The [PNG reader](https://docs.rs/png/0.18.1/png/struct.Reader.html) streams rows into the final buffer. Check cancellation every 32 rows. The [decoder limit](https://docs.rs/png/0.18.1/png/struct.Decoder.html#method.set_limits) is 8 MiB for its tracked intermediate allocations. 16-bit rows round once after alpha multiplication. Adam7 passes scatter into the final buffer. Non-interlaced quarter turns use transposed bands. |
| [WebP](../crates/ultrapxl-image/src/webp.rs) | RIFF WebP content, independent of Windows extensions | Decode through image-webp. Expand opaque RGB backwards in groups of four pixels or premultiply RGBA in place. |
| [Additional stills](../crates/ultrapxl-image/src/still.rs) | HEIC/HEIF and AVIF via `heifer`, JPEG XL via `jxl`, QOI, TGA, Netpbm, farbfeld, Radiance and OpenEXR via `image` | The [HDR conversion](../crates/ultrapxl-image/src/still/heif/hdr.rs) handles selected PQ and HLG AVIFs. BT.2020 conversions from two megapixels can split work between two threads after decoding. Verify output dimensions and reserve full-size storage. The primary image or first visible frame is used. TGA requires its filename extension and a plausible header. |
| [SVG](../crates/ultrapxl-image/src/still/svg.rs) and [PSD](../crates/ultrapxl-image/src/still/psd.rs) | Restricted static SVG rendering via `resvg` and 8-bit RGB or CMYK PSD version 1 merged previews | No SVG image fetching. Skip Photoshop layer data and decode only the compatibility image. See [limits](formats.md). |
| [HEIF variants](../crates/ultrapxl-image/src/still/heif.rs) | Selected JPEG and uncompressed RGB primary items outside the standard heifer path | Probe associated item properties and extents, constrain expansion, and preserve the request’s reservation. |
| [Camera RAW](../crates/ultrapxl-image/src/raw.rs) | Load a pinned [LibRaw runtime](../tools/Install-LibRaw.ps1) on demand with a per-call decoder. WIC can try files that LibRaw cannot open. | Limit the sensor before unpacking. Only the selection worker develops RAW. The optional OpenMP build uses up to four threads for development with at least 4 GiB available physical memory and commit headroom and memory load below 75%. It can expand to eight when the runtime allows it, at least 12 logical processors are available and both headroom checks reach 8 GiB. Below the parallel thresholds use the stock DLL. Thumbnails use embedded camera JPEGs. |
| [WIC](../crates/ultrapxl-image/src/wic.rs) | Remaining formats, unsupported variants, and JPEG or 8-bit PNG requiring a quarter-turn transpose | Use [CopyPixels](https://learn.microsoft.com/en-us/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels) on the worker. Transposed reads poll between bands. A single native decode or WebP call may run to completion. |

A new selection cancels the previous foreground token. Removing a prediction from the active plan cancels its token unless it became the selection. Active reservations stay charged until work exits. Returning to a canceled prediction permits a retry after it exits. Generation and file revision checks still control delivery. Cancellation saves work and never changes tap ordering or the held-key interval.

The current TIFF page or ICO entry travels with [the frame](../crates/ultrapxl-image/src/frame.rs). Changing pages asks the photo worker for a new generation of the same verified file. A page is a view within the file. It does not add items to the gallery. WIC supplies frame order. A bounded [embedded PNG reader](../crates/ultrapxl-image/src/ico.rs) can display RGB-only entries that WIC rejects.

### Animated images

[Animation readers](../crates/ultrapxl-image/src/animation.rs) stream GIF, APNG, animated WebP and eligible SDR AVIF frames. A signature check marks potential animations during still decoding. The selected image starts a [playback worker](../crates/ultrapxl-desktop/src/runtime/playback.rs) on demand. Folder predictions only decode the initial still. The still path must return an initial image. Sequence-only AVIF uses the first decodable frame.

- The worker sends one composited frame and waits for acknowledgement. Dropping the session disconnects its channels so old frames cannot enter a newer session. A separate frame identifier forces a texture update without changing gallery identity. The navigation cache retains the original still.
- The viewer uses the encoded delays with a 10 ms floor. Windows timers and decoding can extend them. The worker reopens the stream at loop boundaries and checks file revision. A finite animation stops on its last frame.
- Pausing and minimizing stop automatic advancement. A period keypress permits one worker reply and leaves the player paused. The selected still, displayed frame, one pending frame, composition buffers and codec memory can coexist. The 48 MiB limit is per canvas. Playback errors leave the available image visible. An APNG may have a separate static poster.
- A repaint can arm the timer for a queued arrow tap only once. Animation frames or metadata updates must never indefinitely postpone a discrete step.

### Local audio

[Listening state](../crates/ultrapxl-desktop/src/viewer/audio.rs) owns a queue independently of the image gallery. A direct track starts while the folder is enumerated. Playlists are parsed off the UI thread. Queue indices preserve duplicate tracks and shuffled history. Search maps visible rows to these indices. Export takes a snapshot of the order and writes a temporary playlist on a worker before replacing the destination. Only the selected path is reflected into the gallery for the native title and file actions. Photo preloading excludes songs.

The [audio worker](../crates/ultrapxl-desktop/src/runtime/audio.rs) shares [private IPC, process accounting and launch policy](../crates/ultrapxl-desktop/src/runtime/media.rs) with video. Audio disables video output and the player window. Normal transitions prequeue one file on the same connection. Waveform drags temporarily suspend prequeueing and fades so previews near the end stay on the current song. In live mode the first seek is immediate. A window timer coalesces movement into the latest target at 50, 90 (default) or 160 ms intervals. Silent scrubbing pauses the backend temporarily. Release-only mode defers all decoder seeks until the drag ends. Release or capture loss commits the selection and restores queue planning. Seek replies separate old clock and end events from the new position. A crossfade temporarily keeps the outgoing process and adjusts both levels as the incoming clock advances. Manual changes reuse the player. The worker matches load replies to playlist entry IDs and associates events with the active selection, including when an intermediate selection never starts. Windows media transport controls belong to the main window and share the cover worker’s bounded PNG through an in-memory stream. Final cleanup closes admission to new player launches and terminates any registered helpers still running after the message loop exits.

[Analysis](../crates/ultrapxl-desktop/src/runtime/audio/analysis.rs) uses cancellable low-priority mono PCM extraction at 8 kHz. A local pipe carries samples into 1,600 peak bins. With the spectrum enabled, selected 50 ms blocks also feed twelve Goertzel bands. Beyond two hours, the stride increases to cap storage. The worker sends progress through a bounded channel. At most eight revision-keyed summaries, 4 MiB of spectrum data and three covers remain cached during listening. A duration-based timeout, a five-second stall check, a 24-hour source limit and memory checks bound extra work. Playback uses the original file independently. The optional player and its licensing and installation rules are shared with video.

### Local video

The desktop [runtime](../crates/ultrapxl-desktop/src/runtime/video.rs) recognizes movie paths during the normal scan. The photo benchmark remains image-only. Predictions exclude movies. A [movie selection](../crates/ultrapxl-desktop/src/viewer/video.rs) clears photo pixels and exposes a transport immediately. A painted movie selection permits another ordered step while the player starts. Holding an arrow can pass through a movie without starting its decoder.

The [host](../crates/ultrapxl-desktop/src/window/video.rs) embeds a disabled child HWND in the available canvas. The [footer](../crates/ultrapxl-desktop/src/ui/video.rs), keyboard and pointer use the same commands and DIP layout. The worker starts mpv paused and muted, passes a preconnected duplex pipe as stdin and observes JSON playback events. On a consecutive movie selection the viewer mutes and pauses a ready player and hides its host. The worker tags events by selection, discards old messages until the next file starts and refreshes metadata even for properties shared by consecutive files. Only then does the viewer reveal the host and restore playback state. A photo, error or interrupted startup retires the session. The worker reaps the process off the window thread.

The [playback panels](../crates/ultrapxl-desktop/src/window/adjust.rs) use a disabled, owner-drawn child over the embedded video. The parent retains keyboard focus and slider capture. [Panel geometry](../crates/ultrapxl-desktop/src/ui/adjustment.rs) drives both hit tests and drawing. Fractional times use existing player events. The normal volume path uses mpv software volume. Above 100%, the viewer adds a labeled gain and peak limiter filter, updates its gain in place and removes it on return to normal volume. New files reset the filter before the current session volume is applied.

[Playback options](../crates/ultrapxl-desktop/src/viewer/video/options.rs) apply saved subtitle styling and decoder preferences. Chapter timestamps, timing offsets and repeat points belong to one selection. The first A–B marker stays in the viewer until a valid second marker arms repeat in mpv. Reusing the player resets both markers and both delays. Picture in picture reuses the same video surface and fullscreen placement restoration, with a resizable, pinned frame on the current monitor.

mpv manages synchronization, decoding, subtitles and presentation. The demuxer uses 12 MiB forward and 4 MiB backward cache settings and a half-second read-ahead. These do not cap codec, GPU, audio or process memory. The player retires between movies if preload headroom is exhausted, its private working set reaches 320 MiB or private commit reaches 640 MiB. The optional RAM label samples the viewer and registered player processes together. Benchmarks still measure the viewer alone. See [verification](verification.md#local-video-playback).

The [details worker](../crates/ultrapxl-desktop/src/runtime/extras.rs) returns overlapping tiles first and caches up to 64 by revision, shrinking to nine under pressure. When Windows has no thumbnail, the worker reuses one silent decoder for the visible strip pass. The [timeline](../crates/ultrapxl-desktop/src/runtime/video/preview.rs) waits 90 ms on hover and uses a separate silent decoder with one replaceable target and a 12-frame cache. The decoder exits after 900 ms idle. Both preview paths avoid speculative remote reads, check the revision and bound extraction to three seconds. They transfer PNG frames through local pipes and validate the final dimensions, up to 128 pixels per side for tiles or 192 for hover. [Frame capture](../crates/ultrapxl-desktop/src/runtime/video/capture.rs) uses the active player and a separate bounded pipe for the full-size PNG.

### Optional photo tools

[Settings](../crates/ultrapxl-desktop/src/settings.rs) works on a copy of the [preferences](../crates/ultrapxl-desktop/src/prefs.rs). The [playback fields](../crates/ultrapxl-desktop/src/settings/media.rs) validate audio and video together before the window applies changes to the active player. The [dialog template](../crates/ultrapxl-desktop/src/settings/layout.rs) and [drawing code](../crates/ultrapxl-desktop/src/settings/paint.rs) also serve the [F1 guide](../crates/ultrapxl-desktop/src/commands/guide.rs). The [control shapes](../crates/ultrapxl-desktop/src/settings/paint/shapes.rs) use GDI+ on native paint surfaces for the lifetime of an open dialog or menu. Direct2D still renders photos. The [menu](../crates/ultrapxl-desktop/src/commands/popup.rs) uses the same palette and keeps system tracking, keyboard navigation and native text. [Shortcut definitions](../crates/ultrapxl-desktop/src/commands/shortcuts.rs) feed the editor, help, menu labels and dispatch. Changing sort on a photo reopens the current path and requests a fresh listing. During playback new folder rules apply on the next open to protect queue edits and playback position. The worker resolves ties by natural name and reverses the resulting order for descending sorts. The core keeps pending jumps relative to the opened path.

The [layout](../crates/ultrapxl-desktop/src/ui/layout.rs) owns the photo toolbar bounds, side arrows and free space for footer text. Hit testing, focus traversal and painting share the same control list. File sizes come from the worker's existing revision. The optional memory timer shares the benchmark's process counters, skips sampling while images load, and only invalidates the window when the rounded reading changes. Fullscreen and minimization suspend the timer.

The [details worker](../crates/ultrapxl-desktop/src/runtime/extras.rs) reads up to 2 MiB for selected EXIF fields and produces thumbnail tiles on request. The current tile samples the displayed photo. The worker decodes neighbors one at a time and caches up to 12 tiles of at most 128 × 96 pixels. A final message distinguishes unavailable tiles from pending ones without changing their positions.

For local JPEGs up to 64 MiB on disk, the strip requests native WIC reduction at 1/2, 1/4 or 1/8 size, with a 4 MiB cap on the reduced frame's BGRA size. Orientation and color conversion can use additional temporary memory. The reduced pixels never enter the viewing or prediction caches. Other supported images and fallback decodes get one quarter of the prediction budget up to a budget of 64 MiB, with a 1 MiB minimum for small files while the strip is visible. Above that threshold the allowance is half the budget, capped at 64 MiB. Full-size prediction still stops at 85% memory load. [Panel geometry](../crates/ultrapxl-desktop/src/ui/panels.rs) is shared by rendering, zoom and hit testing. Closing a panel or navigating cancels obsolete requests.

[Inspection](../crates/ultrapxl-desktop/src/viewer/inspection.rs) pins an immutable reference to the displayed photo and keeps the active selection independent. The reference retains CPU pixels outside the preload budget. Identical panes share graphics resources. Otherwise the reference uses its own visible tiles. [Viewport](../crates/ultrapxl-core/src/viewport.rs) links physical zoom, rotation and relative center. A pixel probe uses the same placement transform as rendering. Histogram work runs on the details worker only when enabled. The RGB and Rec. 709 luma counts exclude fully transparent pixels.

[Printing](../crates/ultrapxl-desktop/src/shell/print.rs) uses the current full-size frame, applies view rotation and composites transparency over white. The Windows printer chooser and driver submission run synchronously. A slow driver can block the viewer. See [color management](color-management.md) for display and print limitations.

## Full-resolution inspection

The viewer holds the oriented, full-resolution CPU image for the selected photo. Direct2D normally keeps a single bitmap. [Tiled uploads](../crates/ultrapxl-desktop/src/render/tiles.rs) handle frames over 384 MiB, custom display transforms and dimensions above the device’s single bitmap limit. BGRA tiles cover up to 2048 × 2048 pixels. Packed frames use 1024 × 1024 tiles and share one temporary BGRA upload buffer per paint, typically about 4 MiB and at most 6.25 MiB. Both add a sampling border wide enough to cover one output pixel at the current reduction, bounded to 2–128 input pixels. A wider border increases scratch and texture size. The renderer applies any monitor transform to the expanded tile. Aliased clips prevent double blending between tiles. Fit can require all tiles. Zooming in releases tiles outside the viewport and panning can upload new ones without repeating the file decode. The complete CPU frame also supports device recovery and direct thumbnail sampling. Clipboard and print output can still allocate a full 32-bit bitmap.

The [Fit cache](../crates/ultrapxl-desktop/src/render/fit.rs) applies to large stills on the flip backend outside comparison. After 1.1 seconds at the same Fit geometry, one paint captures the finished background and photo before drawing any controls, then releases the source textures. An identical paint can reuse that surface at 1:1. A new selection, canvas, theme, scale, rotation or display profile invalidates it. A zoom can require another GPU upload from the full-resolution CPU frame. If the copy fails or the render target exceeds 32 Mi pixels, the normal tiles stay available. Minimizing discards image textures.

[High precision](color-management.md#high-precision-inspection) runs on a separate lazy [worker](../crates/ultrapxl-desktop/src/runtime/precision.rs). It validates file revision before and after decoding. A change of selection cancels the job and replaces its reply channel. The swap chain changes format only for explicit high-precision viewing. The usual SDR frame stays intact for recovery, printing and copying.

These implementation choices preserve full-resolution inspection.

- **Decoder.** Each photo worker lazily initializes one thread-bound WIC factory. Per-file codecs and handles end with the decode. For EXIF orientations 5–8, the WIC path reads up to 16 rows at a time and [transposes the pixels](../crates/ultrapxl-image/src/orientation.rs) into the final buffer. The extra row buffer is at most 2 MiB. JPEG, PNG, TIFF and BMP have a 32,768-pixel side limit and a 1 GiB output ceiling. WIC checks the actual container before using the extended limits and reads frames above 512 MiB in bands of at most 4 MiB. The other decoders keep the 16,384-pixel and 512 MiB ceilings. The same reservation and memory checks apply during fallback. Fixed spans let the compiler unroll the transpose. Partial bands use their actual row count. Codec-internal memory is separate. WebP provides a whole frame and still needs a second buffer for those orientations.
- **Scheduling.** One listing slot and one foreground photo slot hold the latest valid outcomes. A new selection discards unread obsolete frames. Both slots share a wake-up. The viewer suppresses prediction while minimized, even when a decode finishes late. A repeat prediction reuses the decoded neighbor after checking revision and budget.
- **Retiring pixels.** When the last reference to an outgoing frame or history entry holds at least 8 MiB, offer it to the directory worker for release. It has one pending slot. A new scan supersedes an unprocessed release and releases never replace scans. Small buffers and a full slot fall back to ordinary reference counting. A pending release can briefly overlap new allocations.
- **Presentation.** Start decoding before device setup. The first paint checks for completed work after creating the render target, so a decoded image can replace a pending placeholder in the same paint. A generation change updates the native title once. While an image remains on screen, defer requesting a progress repaint up to 75 ms. Worker completion repaints immediately. Other invalidations, including pointer activity and resizes, still paint normally. Windows presentation remains synchronized.
- **Renderer.** Use a hardware D3D11 device, two opaque BGRA display buffers and [DXGI flip discard](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/for-best-performance--use-dxgi-flip-model). Redraw the whole window, end the Direct2D pass and call [Present](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present) with sync interval one. Limit queued frames to one. On resize, detach the old buffer, resize and bind the new buffer. The brush and photo stay on the same device. On initialization failure or a graphics reset, use a synchronized Direct2D window target for the rest of the session and rebuild from the retained CPU image.
- **Texture updates.** For a different photo with identical dimensions, overwrite every pixel before assigning the new generation. On the flip path, replace the texture for transfers of 16 MiB or larger to avoid retaining large driver upload buffers. The threshold uses decoded BGRA size. The fallback retains its previous reuse policy. Repainting the same photo skips the upload on either path.
- **Copy.** Write oriented pixels directly into the Windows clipboard allocation. Preserve the white background for transparency and avoid an intermediate full-size bitmap.

[Local benchmarks](verification.md#benchmark-mode) measure worker wait and draw submission separately. Keeping the CPU image costs memory but makes copying and device recovery independent of whether the original file is still accessible. Revisit that decision only after testing those cases and measuring shared graphics memory. Reduced-resolution decoding of the selected image remains deferred.

## Dependency rules

The arrows show the [desktop package's](../crates/ultrapxl-desktop/Cargo.toml) direct dependencies on other workspace members in 0.1.12. The [core](../crates/ultrapxl-core/Cargo.toml) has no dependencies. The [image crate](../crates/ultrapxl-image/Cargo.toml) uses Windows imaging APIs and Rust codecs independently of the core.

```mermaid
flowchart LR
    host["ultrapxl-desktop<br/>Windows application"] --> core["ultrapxl-core<br/>Navigation, viewport and cache policy"]
    host --> image["ultrapxl-image<br/>Still-image decoding"]
```

## Source map

| Responsibility | Where to look |
| --- | --- |
| File selection, folder order | Core [gallery](../crates/ultrapxl-core/src/navigation.rs) and [natural ordering](../crates/ultrapxl-core/src/ordering.rs) |
| View geometry and memory policy | Core [viewport](../crates/ultrapxl-core/src/viewport.rs) and [cache limits](../crates/ultrapxl-core/src/cache.rs) |
| Decoded image contract, dimensions, file extensions | Image [public types and limits](../crates/ultrapxl-image/src/lib.rs), [frame storage](../crates/ultrapxl-image/src/frame.rs), [codec selection](#decoding-engine) and [orientation](../crates/ultrapxl-image/src/orientation.rs) |
| Startup, preferences, shell and clipboard | Desktop [entry point](../crates/ultrapxl-desktop/src/main.rs), [preferences](../crates/ultrapxl-desktop/src/prefs.rs) and [shell](../crates/ultrapxl-desktop/src/shell.rs) |
| Keyboard, menus, frame and mouse | [Commands](../crates/ultrapxl-desktop/src/commands.rs), [action dispatch](../crates/ultrapxl-desktop/src/window/actions.rs), [frame](../crates/ultrapxl-desktop/src/window/frame.rs), [keyboard focus](../crates/ultrapxl-desktop/src/window/access.rs) and [pointer handling](../crates/ultrapxl-desktop/src/window/pointer.rs) |
| Selection, presentation state, tap queue | Desktop [viewer](../crates/ultrapxl-desktop/src/viewer.rs), [inspection](../crates/ultrapxl-desktop/src/viewer/inspection.rs) and [held-key timer](../crates/ultrapxl-desktop/src/window/hold.rs) |
| Directory scans, file revisions, decoding jobs and preloading | [Runtime](../crates/ultrapxl-desktop/src/runtime.rs) and [photo scheduler](../crates/ultrapxl-desktop/src/runtime/photos.rs) |
| Control layout, drawing and presentation | [Layout](../crates/ultrapxl-desktop/src/ui/layout.rs), [drawing](../crates/ultrapxl-desktop/src/ui/draw.rs), [renderer](../crates/ultrapxl-desktop/src/render.rs) and [flip presentation](../crates/ultrapxl-desktop/src/render/flip.rs) |
| Measurement | [Benchmark entry point and report writer](../crates/ultrapxl-desktop/src/benchmark.rs) and [test methods](verification.md#benchmark-mode) |

Keep fields private to the module that maintains their invariants. Use functions for calculations, enums for a fixed set of actions and outcomes, and traits where implementations actually vary. Avoid an application-wide service locator, shared mutable viewer singleton, generic event bus, or a miscellaneous `utils.rs`. Pass the smallest inputs required. Split a file when it acquires a second independent responsibility.

## The update path

Only the window thread updates the viewer. To trace a press of Right through the application, follow these steps.

1. The window routes a discrete step or a timed repeat to `Viewer::step`. An early tap can wait for the preceding selection to draw. Repeats do not accumulate.
2. `Viewer::advance` asks the core gallery to move. A changed generation starts a request through `Viewer::begin`. Opening a new file also starts a folder scan.
3. The scheduler looks for a reusable frame or a matching decode already in flight. Otherwise a worker reads the file and decodes it. Workers publish owned results and post a wake-up to the window.
4. `Viewer::drain` accepts `Event::Listed` for the current folder session and `Event::Loaded` for the current selection generation. A successful photo resets the viewport to the new dimensions. An error clears the old image.
5. The renderer uploads changed pixels and draws the scene. `Viewer::did_paint` records the first successful presentation of a photo or error so the next queued step can proceed.

Zooming, panning and rotating an already loaded image reuse its pixels. For example, the zoom control dispatches through `window/actions.rs`, uses `Viewport::fit` or `Viewport::actual` and requests a repaint. No codec change is needed to adjust a shortcut.

## Correctness under rapid navigation

Separate **requested selection** from **presented content**. A selected photo can be loading, ready at full resolution, or failed. List discovery is independent. A readable photo stays viewable even if folder access fails. The [viewer tests](../crates/ultrapxl-desktop/src/viewer/tests.rs) exercise ordering and stale completions.

- **Selection.** A folder session rejects late listings after another Open. The gallery generation distinguishes visits to the same path. In A → B → A, the result of the first A cannot replace the final selection simply because both paths match.
- **File revision.** Workers compare creation time, last write time and encoded length. These checks can miss a replacement that preserves all three fields. Explicit reload starts a new session. The viewer has no live directory watcher.
- **Presentation.** Keep the last photo visible while the next loads. File actions require a matching displayed image. A terminal error clears the old frame. Cancellation saves work while the acceptance checks also protect against late results from non-interruptible codecs.
- **Camera previews.** The foreground worker can publish a temporary camera JPEG before developing the full sensor image. They share a single completion slot but have distinct texture keys. A drawn preview can release a queued step. Only the full image is eligible for history, inspection and export. Stale completions cannot replace a newer selection.

## Scheduling and memory

- **Window thread.** Directory enumeration and decoding run on workers. The window handles input, viewport changes, uploads and presentation. Shell dialogs, clipboard operations and recycling currently run on the window thread.
- **Sequential navigation.** The first native repeat starts a [one-shot timer sequence](../crates/ultrapxl-desktop/src/window/hold.rs). Recheck elapsed time since the first successful draw using the saved 65, 100 or 150 ms interval. Release cancels further repeats. A fresh Open, Home, End or direct wheel jump clears pending taps.
- **Large folders.** The directory worker sorts paths before publishing the listing. It can pass the next path to the first decode worker to start prediction early. The viewer applies the result to the gallery on the window thread.
- **Preloading.** Prediction skips UNC-style paths, reparse points, files marked offline or for recall, and encoded files over budget. These checks apply to speculative reads. Explicitly opening a file can still cause network access through Windows.
- **Memory.** The [speculative budget](#current-implementation) covers decoded output. Under pressure, reduce or stop prediction and preserve the selected image at full resolution. Check memory outside that budget separately, especially codec scratch space, clipboard copies and GPU allocations.

## Design constraints for future changes

- Keep handoffs bounded. Stale results can be discarded, but the latest visible request must still reach the window. Avoid blocking sends and waits on the window thread.
- On shutdown, stop new work and invalidate old requests. Workers must be able to exit without the window draining their results. Test closing during a slow read.
- If measured delays warrant moving more shell work off the window thread, preserve COM apartment rules, confirmation and file revision checks. Recheck the selected source before applying a delayed result.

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
| Change prefetch distance | Viewer neighbor selection, scheduler and cache policy tests | No decoder or renderer edit. |
| Replace renderer | Host rendering adapter and startup wiring | Same viewport and selection tests pass. |
| Add video later | Playback adapter, media-specific commands and toolbar, timed presentation | Switching files ends sound and discards late frames. Photo-only startup initializes no playback services. |

Keep a future playback clock, seeking, audio synchronization, and bounded frame queue inside the playback subsystem. Keep playback commands tied to the selected source. The renderer consumes the current frame. Leave room for GPU-backed video surfaces without forcing every frame through a CPU image buffer. Evaluate Media Foundation, FFmpeg, and libmpv when the mixed-media milestone begins. Avoid speculative plugin APIs now.

## Review rules

1. Identify the owner of each new piece of mutable state. A command has one implementation.
2. Check the dependency direction, thread ownership, cancellation path, memory cost, and failure behavior.
3. Add a deterministic test for changed policy and an adapter test for new platform behavior.
4. For changes to startup, navigation, or rendering, attach comparable measurements. Explain trade-offs and update these documents when a boundary changes.
