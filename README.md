# UltraPXL

**A native photo viewer for Windows, written in Rust.** Open a file from Explorer, move through a folder with the arrow keys, and zoom into detail without losing your place.

**Status — 0.1.6 preview for Windows x64.** A working still-image viewer. The design documents describe the longer-term plan, including features outside this preview. The project is intended for open source. A license has yet to be selected.

## Try it

Launch `UltraPXL.exe`, then choose **Open image** or drop a picture onto the window. In Explorer, **Open with** can also point to the executable. No installer or default-app change is required. Press **F1** for shortcuts or right-click for the menu.

| Action | Input |
| --- | --- |
| Browse the folder | Left / Right or Page Up / Page Down, Home / End |
| Adjust continuous browsing | Right-click → Speed when holding arrow keys → Fast (65 ms), Medium (100 ms) or Slow (150 ms) |
| Zoom and pan | Wheel at the pointer, then drag. Zooming out stops at Fit. |
| Switch wheel action | Hold Ctrl, or change the default from the menu |
| Fit / actual pixels | Ctrl+0 / Ctrl+1, or click the zoom value |
| Rotate right / left, view only | Ctrl+R / Ctrl+Shift+R |
| Fullscreen | Double-click the photo or press F11 |
| Start / stop slideshow | F5 or Space, 3.5 seconds per picture |
| Copy image / path | Ctrl+C / Ctrl+Shift+C |
| More options | Right-click, Shift+F10, or the title-bar menu |

JPEG/JFIF, PNG, BMP, WebP, GIF, TIFF and ICO are supported. Animated images display their first frame, TIFF uses page one, and ICO selects a large entry. The decoder caps each side at 16,384 pixels and the decoded frame at 384 MiB. Graphics hardware can impose smaller limits. Clipboard images are flattened on white.

Window position, theme, wheel action and held-key speed are saved in `%LOCALAPPDATA%\UltraPXL\window.ini`. There is no media library or background service. Video, printing, automatic file associations, and an installer are deferred.

## Photo quality and browsing

**Open quickly, use resources efficiently, and respect the image.** UltraPXL decodes the selected photo at full resolution by default. Fit scales it for display, so you can jump straight to 100% and pan across fine detail without waiting for another decode. Under memory pressure, the viewer cuts back on loading neighboring photos first.

The [decoding engine](docs/architecture.md#decoding-engine) chooses a codec from the file contents. It can stop an obsolete JPEG or PNG decode when you change direction or open a different photo. Windows Imaging Component handles formats and variants outside the optimized paths.

Press **Ctrl+1** to inspect actual pixels. Each decoded pixel maps to one physical screen pixel using nearest-neighbor sampling and pixel-aligned placement. Fit and other resized views use linear interpolation, with multisample smoothing for large reductions where supported. UltraPXL applies EXIF orientation and converts images to premultiplied 8-bit BGRA for display. It adds no sharpening, contrast boost, or creative filters. Viewing never rewrites the file.

The current viewer has no end-to-end ICC color management. A 100% view describes pixel geometry. Colors may differ from a color-managed editor.

Single taps and clicks start as soon as the current image has been drawn. Navigation keeps the current photo on screen while the next one loads. A 75 ms timer controls when the progress label appears during keyboard browsing. A ready image displays immediately. Hold an arrow key to browse in order. Once Windows starts repeating, UltraPXL allows at least **65 ms per drawn photo** by default. Slower files can take longer. Releasing the key cancels further repeats. A step already in progress can finish.

UltraPXL prepares one full-resolution neighbor on open. For quick steps within 350 ms of a draw, it can prepare a second photo ahead. It briefly keeps the previous photo for reversals when memory permits. Zooming in from Fit or switching to actual pixels releases the extra predictions. This trades more memory during active browsing for shorter waits. The [shared cache budget](docs/architecture.md#current-014-implementation) adapts to available memory and tops out at 224 MiB. The displayed photo, foreground decoding, codec scratch space and graphics memory are separate. The cache shrinks after one second without navigation and clears after four seconds or on minimize. A photo too large to preload can still open at full detail within the viewer's image limits.

## Build on Windows

Use stable Rust with the x64 MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK including the resource compiler. The preview was built using Rust 1.100.0, Visual Studio 2022 Build Tools, and Windows SDK 10.0.26100.0. Cargo resolves the dependencies in `Cargo.lock`.

```powershell
cargo build --release --locked
.\target\release\UltraPXL.exe
cargo run --release --locked -- "C:\Pictures\sample.jpg"
```

The build writes `target\release\UltraPXL.exe`. The convenient copy in the local project root is separate and ignored by Git. Refresh it after rebuilding with `Copy-Item -LiteralPath .\target\release\UltraPXL.exe -Destination .\UltraPXL.exe` while the root copy is closed.

### Development checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## Start here

| If you're deciding… | Read |
| --- | --- |
| What belongs in the first release? | [Product scope and roadmap](docs/product.md) |
| How should the window look and behave? | [Interface and interaction](docs/interface.md) |
| Where should a change live? | [Architecture and module boundaries](docs/architecture.md) |
| How do we prove it works and feels fast? | [Tests and performance](docs/verification.md) |

## Decisions

| Agreed direction | Engineering proposal to validate |
| --- | --- |
| Windows 10 and 11, x64, written in Rust | A native Win32 window and Direct2D rendering over Direct3D 11 and DXGI |
| Classic Photo Viewer speed and familiar controls in a modern custom frame | A quiet title bar, centered floating toolbar, and a single image canvas |
| Full-resolution inspection and responsive navigation | Adapt background loading to available memory and account for CPU and graphics allocations separately |
| Photos first, video later | One executable with three internal Rust crates and a future playback component |
| Open source, with packaging deferred | Choose a license and review dependency terms before public distribution |

The plans use **agreed** for product decisions, **proposed** for defaults we can change after testing, and **later** for work outside the first photo release. Timings are targets until measured.

## Measuring performance

For a local test, pass an image or a folder of test photos and a new CSV filename. Folder mode visits all supported images directly in that folder. Optionally add a dwell time in milliseconds and `roundtrip` to return through the folder in reverse order. Single-image mode samples memory for 30 seconds. Both modes use the real decoder and a hidden Direct2D window. Normal browsing creates no report.

```powershell
Start-Process -Wait -FilePath .\UltraPXL.exe -ArgumentList '--benchmark "C:\Pictures\Test Photos" "run-01.csv"'
Start-Process -Wait -FilePath .\UltraPXL.exe -ArgumentList '--benchmark "C:\Pictures\Test Photos" "run-02.csv" 65 roundtrip'
```

The CSV includes the codec used for each file, the rendering backend, per-stage draw times, the source of each frame and the current speculative pixel count. Use `--fit-only` at the end of the command to skip the extra 100% draw. See [how to read the results](docs/verification.md#benchmark-mode) and the [image fidelity requirements](docs/product.md#image-fidelity-and-efficiency).
