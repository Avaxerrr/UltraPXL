# Media formats and limits

[Project home](../README.md) · [Camera RAW](#camera-raw) · [Size limits](#size-limits) · [Photo quality and browsing](#photo-quality-and-browsing) · [Color management](color-management.md)

| Files listed in the viewer | What opens |
| --- | --- |
| JPEG (`.jpg`, `.jpeg`, `.jfif`, `.jpe`), PNG, BMP | Still image |
| GIF, WebP, APNG (`.png` or `.apng`) | Still or automatic animation playback, respecting frame delays and loop counts |
| HEIC / HEIF | Primary still image using bundled codecs. Includes selected HEIF JPEG and uncompressed RGB variants |
| AVIF (`.avif`, `.avis`) | Primary still, plus playback of supported 8-bit SDR sequences with the `avis` brand. Some color profiles and transforms limit playback to the still. |
| JPEG XL (`.jxl`) | First visible frame |
| Radiance (`.hdr`), OpenEXR (`.exr`) | [SDR interpretation](color-management.md#floating-point-images) of RGBE or the first non-deep RGB(A) layer. A floating-point buffer can occupy up to 512 MiB. |
| farbfeld (`.ff`, `.farbfeld`) | 16-bit RGBA raster displayed at 8 bits per channel |
| QOI, TGA, Netpbm (`.pbm`, `.pgm`, `.ppm`, `.pam`, `.pnm`) | Raster image |
| SVG | Static preview at intrinsic size. Text, linked or embedded images, animations, masks, filters and patterns are unsupported. |
| PSD | Merged 8-bit RGB or CMYK preview, including transparency, uncompressed or PackBits. Requires compatibility data. |
| Camera RAW | Optional [LibRaw runtime](#camera-raw) or compatible Windows decoder. Model support varies. |
| TIFF (`.tif`, `.tiff`) | First page on open. Switch between pages with **Ctrl+Page Up** and **Ctrl+Page Down**. |
| ICO | Largest readable entry by area among the first 256 on open. Use the same page shortcuts to inspect individual icons in decoder order. A PNG fallback also accepts RGB-only icons rejected by Windows. |

For a multipage TIFF or icon, the right-click menu also lists previous and next page or icon. The current position appears beside the image dimensions. Copy and Print use the selected page. File actions such as moving to the Recycle Bin apply to the entire file.

For supported HDR AVIF, 16-bit PNG, Radiance and OpenEXR stills, right-click and choose **Inspect → High precision on HDR display**. This experimental fullscreen view requires Windows HDR. **Esc** restores the usual SDR view. Read the [color and format limits](color-management.md#high-precision-inspection) before using it to judge exposure.

The [full editions](../README.md#get-started) include playback and editing runtimes. When building from source, see [runtime setup](../CONTRIBUTING.md#video-setup).

## Local audio

The [audio extension list](../crates/ultrapxl-desktop/src/runtime/audio.rs) routes songs to the [audio player](interface.md#audio-playback). See [verified decodes](verification.md#local-audio-playback) for the tested subset.

- **Music and speech** include MP3, MP2, AAC, M4A, M4B, WMA, Ogg, OGA, Opus, WebA, Speex and AMR.
- **Lossless and PCM** include FLAC, ALAC in M4A, WAV, BWF, AIFF, AIFC, WavPack, APE, TAK, TTA, AU and CAF.
- **Other inputs** include MKA, Musepack, AC-3, E-AC-3, DTS and DSD files in DSF or DFF. DSD is decoded to PCM. The output device and Windows mixer can resample the stream. Protected content and native DSD passthrough are outside this feature.
- **Playlists** accept M3U, M3U8 and CUE text up to 16 MiB in UTF-8 or UTF-16 little endian with a byte-order mark. Paths can be absolute or relative to the list on a local fixed drive. Order, duplicate tracks and M3U titles are retained. CUE uses FILE, TRACK AUDIO, TITLE, PERFORMER and INDEX 01. Nested playlists, URLs and network paths are ignored. The reader accepts up to 50,000 tracks within the first 250,001 nonempty lines. Saving writes UTF-8 M3U8 or M3U with absolute paths. Other players may ignore the `#EXTVLCOPT` start and stop times used for CUE excerpts.

Metadata availability depends on the file. FLAC stream headers and PCM codec names provide bit depth where identifiable. The displayed sample rate describes decoded audio. Varying bitrate is normal. Seeking can be approximate in files with missing indexes.

## Local video

The development build recognizes MP4, M4V, MOV, MKV, WebM, AVI, ASF, WMV, MPEG program and transport streams (including TS, MTS and M2TS), VOB, FLV, F4V, OGV, OGM, 3GP, 3G2, DivX, MXF, RM, RMVB, DV, MJPEG, Y4M, IVF, WTV, DVR-MS and selected elementary streams. See the [extension list](../crates/ultrapxl-desktop/src/runtime/video.rs) and [playback controls](interface.md#video-playback).

The complete editions include mpv. For a source build see [playback setup](../CONTRIBUTING.md#video-setup). The files in a container determine whether its picture, audio and subtitles can play. See [tested codec combinations](verification.md#local-video-playback). For eligible local videos, UltraPXL uses Windows thumbnails when available and can extract a preview with mpv when Windows has none. Unknown durations, incomplete indexes and raw streams can limit seeking. Unsupported files remain navigable. Reload with **F2** after fixing a file or installing the runtime.

This is a local file player. Streaming services, DRM, disc menus, audio-only playback and HDR display fidelity are outside this test matrix. The photo color pipeline and memory budgets apply only to images.

## Camera RAW

The [camera extension list](../crates/ultrapxl-image/src/still.rs) includes CR2, CR3, NEF, NRW, ARW, ORF, RW2, RAF, PEF, SRW and DNG. Keep the entire `raw` folder beside `UltraPXL.exe` when extracting a portable release. It includes both LibRaw decoders and their Visual C++ and OpenMP dependencies. For a source build, follow the [LibRaw setup instructions](../CONTRIBUTING.md#camera-raw-setup).

**Settings → Performance → RAW, HEIC, HEIF and AVIF** controls RAW lookahead and the thread limit for still HEIC, HEIF and AVIF photos. Your previous RAW browsing choice carries over. Efficient allows two threads per image, Balanced up to four and Performance up to eight. The viewer lowers these limits when processor or memory headroom is limited. Tiled images benefit most. The setting leaves animation playback and high-precision inspection unchanged.

The following budgets apply to camera RAW files.

| Mode | Local RAW development | Speculative pixel budget |
| --- | --- | --- |
| Efficient | Develop only the selected photo. An embedded preview can be prepared ahead. | Ordinary cache, up to 224 MiB |
| Balanced | Prepare one adjacent RAW after the selection is ready. | Up to 512 MiB |
| Performance (default) | Prepare up to four consecutive RAWs in order. Reuse the previous photo and up to 16 older developed RAWs when reversing. | Up to 1 GiB shared across predictions and history |

Performance can spend more CPU time and memory on files you never open. It targets local RAW sequences and looks back at the folder boundary. A first open, a large jump or a file still being processed can take longer. With less than 8 GiB of free RAM the viewer reduces the lookahead. The viewer estimates the working space for each sensor before unpacking it. At 75% memory load or when available RAM or Windows commit headroom falls below that estimate, background development stops. Extra RAW history and predictions beyond the nearest file expire after 12 seconds of inactivity. The nearest prediction expires after 30 seconds. Minimizing clears predictions. Decoder scratch space, the selected image and graphics resources use separate memory.

The parallel LibRaw runtime shares scaling, color conversion and output across CPU cores even with GPU RAW off. This speeds up full development and can raise CPU usage during a decode. It does not change camera previews or files already in the disk cache. See the [timings and trade-offs](verification.md#raw-processing-and-scheduling-trials).

**GPU RAW (beta)** is optional. For compatible Bayer sensors it accelerates the step that reconstructs color at each pixel. It requires the GPU-enabled parallel LibRaw runtime, enough memory and a Direct3D 11 hardware device supporting compute shader model 5. Other processing, including the camera JPEG, remains on the CPU. Some cameras use another interpolation method, including X-Trans. A busy device, insufficient headroom or missing GPU support leaves development on the CPU. The GPU can use more power and memory. See [measured performance and limits](verification.md#raw-disk-cache-and-gpu-experiments).

**RAW disk cache (2 GiB)** is a separate opt-in setting. UltraPXL can reuse a developed local RAW after closing and reopening the viewer. It saves only selected LibRaw results, at full display resolution. Cache files contain unencrypted pixels and can remain after the original is deleted. See [how to clear the cache](interface.md#intended-state-transitions). A missing, invalid or stale entry falls back to normal development. First visits and uncached files still require decoding.

**RAW camera previews** is independent of the mode. An embedded camera JPEG can appear with a **Camera preview** label while the worker develops the full RAW. Clear **Settings → Performance → RAW camera previews** to wait for the developed photo on subsequent selections. The final image can differ from the preview in crop, white balance and contrast. Inspection, copying and printing become available when development finishes. Cameras without a usable preview open directly to the developed image. LibRaw input is capped at 512 MiB and the sensor at 67,108,864 pixels.

## Size limits

The [extension list](../crates/ultrapxl-image/src/lib.rs) controls folder browsing and the Open dialog. The decoder checks the file contents. JPEG, PNG, TIFF and BMP stills can reach 32,768 pixels on either side with a maximum decoded frame of 1 GiB. Other decoders keep limits of 16,384 pixels per side and 512 MiB or less. Codec-specific limits still apply. Frames above 384 MiB require memory load below 75% and at least eight times the frame size in both available physical memory and commit headroom. These checks use the full four-byte display size. Video memory and decoder workspace are separate.

Playback has a separate limit of 48 MiB per decoded canvas. Larger animations keep their still image when decodable. SVG previews are limited to 4 MiB of UTF-8 input and 16,777,216 pixels.

## Photo quality and browsing

**Open quickly, use resources efficiently, and respect the image.** UltraPXL decodes the selected photo at full resolution by default. Fit scales it for display, so you can jump straight to 100% and pan across fine detail without waiting for another decode. Under memory pressure, the viewer cuts back on loading neighboring photos first.

The [decoding engine](architecture.md#decoding-engine) chooses a codec from the file contents. It can stop an obsolete JPEG or PNG decode when you change direction or open a different photo. Windows Imaging Component handles formats and variants outside the optimized paths.

Press **Ctrl+1** to inspect actual pixels. Each decoded pixel maps to one physical screen pixel using nearest-neighbor sampling and pixel-aligned placement. Fit and other resized views use linear interpolation, with multisample smoothing for large reductions where supported. UltraPXL applies EXIF orientation and converts images to premultiplied 8-bit BGRA for display. It adds no sharpening, contrast boost, or creative filters. Viewing never rewrites the file.

Supported [ICC profiles](color-management.md) are converted to 8-bit sRGB. The display path can also use an SDR monitor profile. Press **I** to see the detected profile status on supported formats. Wide-gamut colors, HDR highlights and printer output may differ from a professional editor.

Single taps and clicks start as soon as the current image has been drawn. Navigation keeps the current photo on screen while the next one loads. A 75 ms timer controls when the progress label appears during keyboard browsing. A ready image displays immediately. Hold an arrow key to browse in order. Once Windows starts repeating, UltraPXL allows at least **65 ms per drawn photo** by default. Slower files can take longer. Releasing the key cancels further repeats. A step already in progress can finish.

For ordinary photos, UltraPXL prepares one full-resolution neighbor on open when memory permits. [Camera RAW](#camera-raw) has separate options. For quick steps within 350 ms of a draw, it can prepare a second photo ahead. It briefly keeps the previous photo for reversals when memory permits. Zooming in from Fit or switching to actual pixels releases the extra predictions. This trades more memory during active browsing for shorter waits. The [ordinary cache budget](architecture.md#current-implementation) adapts to available memory and tops out at 224 MiB. The displayed photo, foreground decoding, codec scratch space and graphics memory are separate. The cache shrinks after one second without navigation and clears after four seconds or on minimize. A photo too large to preload can still open at full detail within the viewer's image limits.

UltraPXL keeps every decoded pixel in RAM so you can zoom and pan without reopening the file. For eligible large, opaque images it stores one byte per grayscale pixel or three per color pixel. A 12,288 × 12,288 grayscale photo then needs 144 MiB for the pixels instead of 576 MiB. The viewer expands visible tiles as it sends them to the GPU. Fit can require the whole image initially. After a pause, eligible large images keep a screen-sized Fit copy on the GPU. The full-resolution CPU frame remains ready for zooming. See [memory and timing measurements](verification.md#desktop-results-for-0116).

For example, a 12,316 × 4,218 JPEG expands to about 198 MiB in memory (width × height × 4 bytes), regardless of its compressed file size. That buffer stays available while the photo is on screen. To compare idle memory across viewers, open the same photo, let preloading settle and measure the same [memory counter](verification.md#benchmark-mode) in each process.

## Quick Edit photo formats

The editor reads the original file on a worker for each export. Slider previews reuse one scaled copy with a maximum side of 1,440 pixels. The editor applies the crop to the oriented source, then rotates, flips and straightens it. It applies adjustments and markup before the final resize. The live preview approximates resampling, fine lines, sharpening and noise reduction at screen size. Use the compression preview to inspect an actual encode. Size estimates vary with image content.

JPEG, PNG, WebP, BMP and supported TIFF, QOI, farbfeld and Netpbm images use a separate straight-alpha RGBA16 working buffer. PNG and TIFF can keep 16-bit integer samples down to the last bit during exact crops and right-angle rotations. Other decoders and selected animation frames or later pages can use the viewer’s 8-bit SDR rendering. Check the export summary for that fallback. It can limit HDR highlights, gamut and depth. RAW exports use developed pixels, PSD uses the merged preview and SVG uses the rasterized rendering. Export writes one still, including when selecting a frame or page. Frame and page indexes start at zero.

| Output | Options and limits |
| --- | --- |
| PNG | Lossless 8- or 16-bit RGB or RGBA. Compression level changes encoding effort. Supports DPI, RGB ICC and selected EXIF fields. |
| JPEG | 8-bit with quality, chroma subsampling, progressive encoding, DPI, RGB ICC and selected EXIF fields. Transparent areas use the chosen background. |
| TIFF | Uncompressed 8- or 16-bit RGB or RGBA with optional RGB ICC. |
| BMP | Uncompressed 8-bit RGB with a solid background. |
| WebP | Lossless in Auto and Lossless modes. Other modes use the optional FFmpeg encoder with reduced chroma resolution. Prefer lossless for colored text and sharp graphics. Supports transparency, RGB ICC and selected EXIF fields. |
| JPEG XL | Requires FFmpeg with libjxl. Auto and Lossless use lossless encoding. Other modes use the quality value. Supports transparency. |
| AVIF | Requires FFmpeg with libaom-av1. Lossy 8- or 10-bit output with a solid background. |

For JPEG input and output, **Auto** with the original quality setting, automatic chroma and unchanged DPI can preserve the original JPEG coefficients. This works for eligible YCbCr files up to 16 MiB and 32 megapixels with compatible quarter turns, flips and block-aligned crops. The exact grid depends on chroma sampling. A typical 4:2:0 image uses 16 × 16 blocks. The editor checks for exact geometry before offering this path. Other edits require a new encode. Choose **Lossless** to reject a lossy encode, or export a PNG or TIFF to preserve the rendered pixels. Lossless encoding cannot recover detail already missing from the source.

When supported, **Keep metadata** retains selected camera, author and date fields. **Keep location** controls GPS fields. New files omit the original thumbnail, camera maker notes and unrelated application metadata. Review metadata separately before sharing sensitive material. Blur and pixelation obscure content but can leave recognizable detail. Unsupported output profiles use an sRGB conversion for recognized RGB input profiles. An export can still look different in programs that ignore color profiles.

The photo editor limits both source and output to 32,768 pixels per side and 67,108,864 pixels in total. Memory headroom checks can lower these limits. Optional photo encoders use the same local editing runtime as video export. Run `cargo test --locked -p ultrapxl-desktop optional_photo_encoders -- --ignored` with the runtime available to check AVIF, JPEG XL and lossy WebP.
