# UltraPXL

**A native photo viewer for Windows, written in Rust.** Open a file from Explorer, move through a folder with the arrow keys, and zoom into detail without losing your place.

**Status — 0.1.1 preview for Windows x64.** A working still-image viewer. The design documents describe the longer-term plan, including features outside this preview. The project is intended for open source. A license has yet to be selected.

## Try it

Launch `UltraPXL.exe`, then choose **Open image** or drop a picture onto the window. In Explorer, **Open with** can also point to the executable. No installer or default-app change is required. Press **F1** for shortcuts or right-click for the menu.

| Action | Input |
| --- | --- |
| Browse the folder | Left / Right, Home / End |
| Zoom and pan | Wheel at the pointer, then drag |
| Switch wheel action | Hold Ctrl, or change the default from the menu |
| Fit / actual pixels | Ctrl+0 / Ctrl+1, or click the zoom value |
| Rotate right / left, view only | Ctrl+R / Ctrl+Shift+R |
| Fullscreen | Double-click the photo or press F11 |
| Start / stop slideshow | F5 or Space, 3.5 seconds per picture |
| Copy image / path | Ctrl+C / Ctrl+Shift+C |
| More options | Right-click, Shift+F10, or the title-bar menu |

JPEG/JFIF, PNG, BMP, WebP, GIF, TIFF and ICO are supported. Animated images display their first frame, TIFF uses page one, and ICO selects a large entry. The decoder caps each side at 16,384 pixels and the decoded frame at 384 MiB. Graphics hardware can impose smaller limits. Clipboard images are flattened on white.

Window position, theme and wheel preference are saved in `%LOCALAPPDATA%\UltraPXL\window.ini`. There is no media library or background service. Video, printing, automatic file associations, and an installer are deferred.

## Photo quality and browsing

Press **Ctrl+1** to inspect actual pixels. Each decoded pixel maps to one physical screen pixel using nearest-neighbor sampling and pixel-aligned placement. Fit and other resized views use linear interpolation, with multisample smoothing for large reductions where supported. UltraPXL applies EXIF orientation and converts images to premultiplied 8-bit BGRA for display. It adds no sharpening, contrast boost, or creative filters. Viewing never rewrites the file.

Holding Left or Right waits for each frame to be drawn before accepting the next repeat. Individual taps are processed in order. Background decoding prepares at most one full-resolution neighbor in the travel direction and releases it after four seconds idle. The 64 MiB maximum for that extra frame excludes the visible photo, graphics resources and temporary decoding work. Oversized neighbors are decoded on demand.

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
| Adaptive caching with responsive high-refresh interaction | A bounded decoder queue and separate budgets for decoded pixels and GPU textures |
| Photos first, video later | One executable with three internal Rust crates and a future playback component |
| Open source, with packaging deferred | Choose a license and review dependency terms before public distribution |

The plans use **agreed** for product decisions, **proposed** for defaults we can change after testing, and **later** for work outside the first photo release. Timings are targets until measured.

## Next milestone

Capture launch and interaction timings on the reference hardware, then decide where preview decoding or GPU preloading helps. See the [milestones](docs/product.md#delivery-order) and [validation plan](docs/verification.md#first-milestone). Keep behavior, ownership and tests together when changing the plan.
