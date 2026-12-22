# UltraPXL

**A native Windows photo viewer written in Rust.** Open a picture from Explorer, browse its folder with the arrow keys, and zoom in to inspect individual pixels. Viewing and rotating leave the original files untouched.

**0.1.26 preview · Windows x64 · Photos and animated images**

[Windows releases](https://github.com/Avaxerrr/UltraPXL/releases) · [Build from source](#build-on-windows) · [Changes](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [MIT license](LICENSE)

![UltraPXL in dark mode displaying the center of the Milky Way with its compact photo toolbar and zoom controls](docs/screenshots/viewer.png)

*Image credit — [NASA/JPL-Caltech, Stars Gather in “Downtown” Milky Way](https://www.jpl.nasa.gov/news/stars-gather-in-downtown-milky-way/).*

## Try it

1. Open [Releases](https://github.com/Avaxerrr/UltraPXL/releases) and choose the Windows x64 ZIP under **Assets**. If no build has been published yet, [build from source](#build-on-windows).
2. Extract the entire ZIP into a folder. Keep the `raw` subfolder alongside `UltraPXL.exe` for camera RAW support.
3. Run `UltraPXL.exe` and drop in a photo. Use **←** and **→** to browse, **Ctrl+1** for actual pixels and **double-click** to fit the photo again.

You can also use **Open image** or Explorer’s **Open with**. No installer or default-app change is required. Press **F1** for shortcuts or right-click for the menu.

Hover halfway up the left or right edge of the photo area to reveal that side’s navigation arrow. The bottom-left buttons toggle thumbnails, image information and slideshow. Zoom and fullscreen are at the bottom right. For RAM usage, press **Ctrl+,**, check **Show RAM usage** at the bottom left, and save. The reading appears beside the zoom controls when space permits. [See the interface guide](docs/interface.md#windowed-layout).

| Action | Input |
| --- | --- |
| Open / reload | Ctrl+O or drop a file / right-click → Reload file |
| Browse the folder | Left / Right at Fit, Page Up / Page Down at any zoom, Home / End or mouse Back / Forward |
| Adjust continuous browsing | Right-click → Speed when holding arrow keys → Fast (65 ms), Medium (100 ms) or Slow (150 ms) |
| Zoom and pan | Wheel at the pointer or + / − at the center. Drag or use the arrow keys to pan when the photo extends beyond the canvas. Zooming out stops at Fit. |
| Wheel shortcuts | Ctrl+wheel zooms and Shift+wheel browses over the canvas. Set the plain wheel action in the menu. |
| Fit / actual pixels | Double-click the photo or press Ctrl+0 to fit and recenter. Ctrl+1 shows actual pixels. |
| Rotate right / left, view only | Ctrl+R or Ctrl+. / Ctrl+Shift+R |
| Fullscreen | F11, F or Enter when no control has focus |
| Start / stop slideshow | F5 or Space, 3.5 seconds per picture by default |
| Pause, resume or replay an animation | A |
| Pause and advance one frame | Period (.) |
| Pin the current photo on the left for comparison / unpin it | C |
| Show a pixel’s coordinates, RGBA and hex value | P |
| Toggle the RGB and luma histogram | H |
| Previous / next TIFF page or ICO entry | Ctrl+Page Up / Ctrl+Page Down |
| Focus toolbar buttons, activate, dismiss | Tab or Shift+Tab, Enter or Space, Esc |
| Show image details and EXIF / thumbnail strip | I or Ctrl+I / T in windowed mode |
| Transparency grid / always on top | B / Ctrl+T |
| Print the current image | Ctrl+P |
| Settings and shortcut editor | Ctrl+, |
| Copy image / path | Ctrl+C / Ctrl+Shift+C |
| Show in Explorer / file properties | Right-click → Show in folder / Alt+Enter |
| Request a move to the Recycle Bin | Delete, then review the path and confirm on a local fixed drive |
| Stop slideshow, then leave fullscreen | Esc, once for each active mode |
| Help / more options | F1 / right-click, Shift+F10, or the title-bar menu |

By default, UltraPXL browses the current folder in natural filename order (`2.jpg` before `10.jpg`). It stops at each end and leaves subfolders alone. Local fixed-drive folders refresh automatically after additions, edits, renames and removals. Use **Reload file** (F2) on network and removable drives or if automatic refresh is unavailable.

### Inspect two photos

1. Press **C** to pin a snapshot of the current photo on the left. Browse or open another photo on the right.
2. Use **Ctrl+1** and drag to compare the same relative area at actual pixels. Zoom and rotation are linked. **Ctrl+0** fits each image to its own pane.
3. Press **P** to sample either pane. **H** shows the current photo’s histogram and pauses a playing animation. File commands act on the right-hand selection.
4. Press **C** again to release the pinned frame. Pinning can keep a second full image in memory.

For supported HDR AVIF, 16-bit PNG, Radiance and OpenEXR stills, right-click and choose **Inspect → High precision on HDR display**. This experimental fullscreen view requires Windows HDR. **Esc** restores the usual SDR view. Read the [color and format limits](docs/color-management.md#high-precision-inspection) before using it to judge exposure.

## Formats and limits

| Files listed in the viewer | What opens |
| --- | --- |
| JPEG (`.jpg`, `.jpeg`, `.jfif`, `.jpe`), PNG, BMP | Still image |
| GIF, WebP, APNG (`.png` or `.apng`) | Still or automatic animation playback, respecting frame delays and loop counts |
| HEIC / HEIF | Primary still image using bundled codecs. Includes selected HEIF JPEG and uncompressed RGB variants |
| AVIF (`.avif`, `.avis`) | Primary still, plus playback of supported 8-bit SDR sequences with the `avis` brand. Some color profiles and transforms limit playback to the still. |
| JPEG XL (`.jxl`) | First visible frame |
| Radiance (`.hdr`), OpenEXR (`.exr`) | [SDR interpretation](docs/color-management.md#floating-point-images) of RGBE or the first non-deep RGB(A) layer. A floating-point buffer can occupy up to 512 MiB. |
| farbfeld (`.ff`, `.farbfeld`) | 16-bit RGBA raster displayed at 8 bits per channel |
| QOI, TGA, Netpbm (`.pbm`, `.pgm`, `.ppm`, `.pam`, `.pnm`) | Raster image |
| SVG | Static preview at intrinsic size. Text, linked or embedded images, animations, masks, filters and patterns are unsupported. |
| PSD | Merged 8-bit RGB or CMYK preview, including transparency, uncompressed or PackBits. Requires compatibility data. |
| Camera RAW | Optional [LibRaw runtime](#camera-raw-setup) or compatible Windows decoder. Model support varies. |
| TIFF (`.tif`, `.tiff`) | First page on open. Switch between pages with **Ctrl+Page Up** and **Ctrl+Page Down**. |
| ICO | Largest readable entry by area among the first 256 on open. Use the same page shortcuts to inspect individual icons in decoder order. A PNG fallback also accepts RGB-only icons rejected by Windows. |

For a multipage TIFF or icon, the right-click menu also lists previous and next page or icon. The current position appears beside the image dimensions. Copy and Print use the selected page. File actions such as moving to the Recycle Bin apply to the entire file.

The [extension list](crates/ultrapxl-image/src/lib.rs) controls folder browsing and the Open dialog. The decoder checks the file contents. JPEG, PNG, TIFF and BMP stills can reach 32,768 pixels on either side with a maximum decoded frame of 1 GiB. Other decoders keep limits of 16,384 pixels per side and 512 MiB or less. Codec-specific limits still apply. Frames above 384 MiB require memory load below 75% and at least eight times the frame size in both available physical memory and commit headroom. These checks use the full four-byte display size. Video memory and decoder workspace are separate.

UltraPXL keeps every decoded pixel in RAM so you can zoom and pan without reopening the file. For eligible large, opaque images it stores one byte per grayscale pixel or three per color pixel. A 12,288 × 12,288 grayscale photo then needs 144 MiB for the pixels instead of 576 MiB. The viewer expands visible tiles as it sends them to the GPU. Fit can require the whole image initially. After a pause, eligible large images keep a screen-sized Fit copy on the GPU. The full-resolution CPU frame remains ready for zooming. See [memory and timing measurements](docs/verification.md#desktop-results-for-0116).

Run the portable viewer directly or use the [optional per-user installer](CONTRIBUTING.md#per-user-installation-and-testing). Registration adds UltraPXL as a choice in Windows. You choose the default app yourself. Video playback remains outside this build.

Playback has a separate limit of 48 MiB per decoded canvas. Larger animations keep their still image when decodable. SVG previews are limited to 4 MiB of UTF-8 input and 16,777,216 pixels. The [camera extension list](crates/ultrapxl-image/src/still.rs) includes CR2, CR3, NEF, NRW, ARW, ORF, RW2, RAF, PEF, SRW and DNG.

## Check for updates

Open **⋯ → About UltraPXL → Check for updates**. The viewer compares your version with the latest published GitHub release only when you ask. It sends no photos, filenames or settings. The check never downloads or installs an update.

![About UltraPXL with the installed version, manual update check and GitHub releases button](docs/screenshots/about.png)

To update a portable copy, select **GitHub releases**, extract the new Windows ZIP into a fresh folder, then close the old viewer and start the new one. Preferences carry over. For a per-user installation, follow the [upgrade instructions](CONTRIBUTING.md#per-user-installation-and-testing).

## Files and settings

- **Copy image** puts the full image on the Windows clipboard, including rotation, with transparency flattened over white. **File actions → Copy with transparency** supplies a 32-bit DIBV5 for compatible editors. **Copy file path** copies text. Neither command saves an edited file.
- **Delete** asks for confirmation and rechecks the local file identity, size and timestamps before requesting recycling through Windows. Cancel if the path is unexpected or Windows warns about permanent deletion. While a new selection loads, file actions are unavailable.
- **Image information** shows dimensions, file size, decoder and available EXIF tags. Scroll over the panel for more rows. **Thumbnail strip** shows three to nine slots depending on window width. Click a tile or turn the wheel over the strip to navigate. Dots indicate a pending preview. An image icon marks an unavailable preview and remains clickable.
- **Print** opens the Windows printer dialog and fits the whole oriented frame on one page. Transparent areas print over white. For an animation, pause on the desired frame first.
- **Settings** lets you change the theme, wheel behavior, arrow speed, slideshow interval, sorting and 21 shortcuts. You can follow the Windows theme, loop slideshows, keep zoom and pan between photos, and set the wheel zoom step to 10%, 20% or 40%. Choose name, date modified, file size or file type and optionally reverse the order. Changing sort reopens the selected file. **F1** lists your current keys.
- On normal close, window placement and preferences are saved in `%LOCALAPPDATA%\UltraPXL\window.ini`. To reset them, close all viewer windows and rename that file.
- UltraPXL keeps no photo history in its settings and runs no library service or telemetry. Opening a file reads its folder and can preload nearby local photos. Prediction skips network drives and detected offline or recall-on-access files. Opening a selected network or cloud file can still fetch data.
- **File actions → Open with** opens the Windows application chooser. **Set as desktop wallpaper** asks before applying the original file to all displays. View-only rotations and the selected page of a multipage file do not change that file.

## Photo quality and browsing

**Open quickly, use resources efficiently, and respect the image.** UltraPXL decodes the selected photo at full resolution by default. Fit scales it for display, so you can jump straight to 100% and pan across fine detail without waiting for another decode. Under memory pressure, the viewer cuts back on loading neighboring photos first.

The [decoding engine](docs/architecture.md#decoding-engine) chooses a codec from the file contents. It can stop an obsolete JPEG or PNG decode when you change direction or open a different photo. Windows Imaging Component handles formats and variants outside the optimized paths.

Press **Ctrl+1** to inspect actual pixels. Each decoded pixel maps to one physical screen pixel using nearest-neighbor sampling and pixel-aligned placement. Fit and other resized views use linear interpolation, with multisample smoothing for large reductions where supported. UltraPXL applies EXIF orientation and converts images to premultiplied 8-bit BGRA for display. It adds no sharpening, contrast boost, or creative filters. Viewing never rewrites the file.

Supported [ICC profiles](docs/color-management.md) are converted to 8-bit sRGB. The display path can also use an SDR monitor profile. Press **I** to see the detected profile status on supported formats. Wide-gamut colors, HDR highlights and printer output may differ from a professional editor.

Single taps and clicks start as soon as the current image has been drawn. Navigation keeps the current photo on screen while the next one loads. A 75 ms timer controls when the progress label appears during keyboard browsing. A ready image displays immediately. Hold an arrow key to browse in order. Once Windows starts repeating, UltraPXL allows at least **65 ms per drawn photo** by default. Slower files can take longer. Releasing the key cancels further repeats. A step already in progress can finish.

When memory permits, UltraPXL prepares one neighbor on open. Ordinary photos use full resolution. RAW files use only an embedded preview for this step. For quick steps within 350 ms of a draw, it can prepare a second photo ahead. It briefly keeps the previous photo for reversals when memory permits. Zooming in from Fit or switching to actual pixels releases the extra predictions. This trades more memory during active browsing for shorter waits. The [shared cache budget](docs/architecture.md#current-implementation) adapts to available memory and tops out at 224 MiB. The displayed photo, foreground decoding, codec scratch space and graphics memory are separate. The cache shrinks after one second without navigation and clears after four seconds or on minimize. A photo too large to preload can still open at full detail within the viewer's image limits.

For example, a 12,316 × 4,218 JPEG expands to about 198 MiB in memory (width × height × 4 bytes), regardless of its compressed file size. That buffer stays available while the photo is on screen. To compare idle memory across viewers, open the same photo, let preloading settle and measure the same [memory counter](docs/verification.md#benchmark-mode) in each process.

## Build on Windows

Install stable Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ Build Tools and a Windows SDK with the resource compiler (`rc.exe`). The development build used Rust 1.100.0, Visual Studio 2022 Build Tools and Windows SDK 10.0.26100.0. Minimum versions have yet to be established.

From the repository root in PowerShell, build the executable and open a [bundled test image](crates/ultrapxl-image/tests/fixtures/grid.png).

```powershell
cargo build --release --locked
.\target\release\UltraPXL.exe .\crates\ultrapxl-image\tests\fixtures\grid.png
```

Launch `.\target\release\UltraPXL.exe` without arguments for an empty window. To open a different image, pass its path in quotes. The [build script](crates/ultrapxl-desktop/build.rs) generates the icon and embeds Windows resources.

### Camera RAW setup

For the optional Windows x64 decoder, run the [setup script](tools/Install-LibRaw.ps1) from the project root. It verifies the pinned LibRaw 0.22.3 archive and places the runtime and notices in the Cargo output directories. This is a separate download. For offline setup pass `-Archive` with the path to the same Win64 ZIP.

```powershell
pwsh -NoProfile -File .\tools\Install-LibRaw.ps1
```

For faster development, add `-Parallel` to the setup command. This also builds `libraw-parallel.dll` from the same source using Visual Studio x64 C++ tools. UltraPXL normally uses up to four threads. It can use eight with at least 12 available logical processors, 8 GiB each of available RAM and commit headroom, and memory load below 75%. Parallel development can temporarily use more RAM. Without the optional DLL or the Microsoft OpenMP runtime, UltraPXL uses the stock DLL. To switch back to the stock implementation, close UltraPXL and move `libraw-parallel.dll` out of `raw`.

Keep the `raw` directory beside `UltraPXL.exe` when copying the viewer. LibRaw loads on demand and needs the Microsoft Visual C++ runtime. The app also works without it. In that case Windows handles camera formats where a suitable codec is installed.

For RAW files, only the selected photo undergoes full development. With room in the cache, UltraPXL can prepare the next local file's embedded JPEG in advance. An embedded camera JPEG can appear with a **Camera preview** label while the worker develops the full RAW. Clear **Settings → RAW camera previews** to wait for the developed photo on subsequent selections. The final image can differ from the preview in crop, white balance and contrast. Inspection, copying and printing become available when development finishes. Cameras without a usable preview open directly to the developed image. LibRaw input is capped at 512 MiB and the sensor at 67,108,864 pixels.

### Development checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## Documentation

| Question | Guide |
| --- | --- |
| What has changed in each preview? | [Changelog](CHANGELOG.md) |
| What belongs in the first photo release and what comes later? | [Product scope and roadmap](docs/product.md) |
| Which controls work today and how should the interface evolve? | [Interface and interaction](docs/interface.md) |
| Where does each part of the viewer live? | [Architecture and module boundaries](docs/architecture.md) |
| How can I reproduce the checks or report a problem? | [Contributor guide](CONTRIBUTING.md) |
| How were speed, memory and fidelity measured? | [Tests and performance](docs/verification.md) |

## Measuring performance

For a local test, pass an image or a folder of test photos and a new CSV filename. Folder mode visits all supported images directly in that folder. Optionally add a dwell time in milliseconds and `roundtrip` to return through the folder in reverse order. Single-image mode samples memory for 30 seconds. Both modes use the real decoder and a hidden Direct2D window. They measure the initial still for animations, with playback and optional panels disabled. Normal browsing creates no report.

The following round trip uses the five bundled images. Expect nine rows. Choose a fresh filename for each run.

```powershell
$run = Start-Process -Wait -PassThru -WindowStyle Hidden -FilePath .\target\release\UltraPXL.exe -ArgumentList '--benchmark "crates\ultrapxl-image\tests\fixtures" "target\smoke.csv" 65 roundtrip'
if ($run.ExitCode -ne 0) { throw 'Benchmark failed. Check the input and use a new CSV filename.' }
Import-Csv .\target\smoke.csv | Format-Table position, width, height, codec, source
```

The CSV includes the codec used for each file, the rendering backend, per-stage draw times, the source of each frame and the bytes held and reserved for preloading. Use `--fit-only` at the end of the command to skip the extra 100% draw. See [how to read the results](docs/verification.md#benchmark-mode) and the [image fidelity requirements](docs/product.md#image-fidelity-and-efficiency).

## License

UltraPXL is licensed under the [MIT License](LICENSE). Third-party components retain their own licenses. Portable builds include `THIRD-PARTY.txt` and, when bundled, LibRaw notices in `raw`.
