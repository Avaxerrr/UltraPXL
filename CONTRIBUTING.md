# Working on UltraPXL

[Project home](README.md) · [Architecture](docs/architecture.md) · [Verification](docs/verification.md) · [Changelog](CHANGELOG.md)

UltraPXL is a Windows still-image viewer preparing for an open-source release. The project license and contribution terms are pending. This guide covers local development, reproducible reports and review.

## Set up a checkout

Use the [Windows build prerequisites](README.md#build-on-windows). Run commands from the repository root in PowerShell. If you installed Rust using rustup, `rustup component add rustfmt clippy` installs the formatting and lint tools. Check `rustc -Vv` for the `x86_64-pc-windows-msvc` host. A missing `link.exe` or `rc.exe` usually points to the C++ toolchain or Windows SDK.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --release --locked
cargo build --release --locked
.\tools\Test-UltraPXL.ps1 -Executable .\target\release\UltraPXL.exe -Rounds 1
```

Add `-Features` to the last command to exercise the mixed animation gallery, shortcut remapping, thumbnail and information toggles, and slideshow. The last command runs the [native navigation test](tools/Test-UltraPXL.ps1) with isolated settings. Expect 16 ordered steps at each of 65, 100 and 150 ms. The test uses a hidden window. Check visible pacing, focus, DPI transitions and fullscreen on a real display separately.

## Choose a focused check

| Change | Where to start | What to verify |
| --- | --- | --- |
| Order, zoom or memory policy | `cargo test --locked -p ultrapxl-core` | Natural order, bounds, rotation, zoom anchor and cache limits |
| Decoder or format | `cargo test --locked -p ultrapxl-image` | Dimensions, oriented pixels, alpha, failed input and cancellation |
| Rendering, input or scheduling | `cargo test --locked -p ultrapxl-desktop` | Late completions, tap order, release, device fallback and texture updates |
| Startup or browsing speed | [Benchmark example](README.md#measuring-performance) and [comparison procedure](docs/verification.md#benchmark-mode) | Compare the same files and build profile, with matching dwell and navigation order |

The [five basic test images](crates/ultrapxl-image/tests/fixtures) are tiny grids. They make the basic checks reproducible without downloading photographs. They cannot establish performance on large files. Separate [still fixtures](crates/ultrapxl-image/tests/still) and [animation fixtures](crates/ultrapxl-image/src/animation/fixtures) exercise the extended decoders. The regular suite compares the grids with WIC. The ignored [corpus test](docs/verification.md#reference-pixel-check) accepts your own local reference images.

### Optional large image comparison

Choose a folder with at least one opaque 8-bit grayscale or RGB image above 384 MiB in BGRA, such as a 12,288 × 12,288 grayscale PNG without rotation or a color profile. The test holds both the full BGRA reference and the display frame. It checks dimensions, every output byte and the memory reservation. It fails if no file uses compact storage.

```powershell
$env:ULTRAPXL_LARGE_DIR = 'D:\Photos\Large rasters'
cargo test --release --locked -p ultrapxl-image --lib large_display_pixels_match_full_decode -- --ignored --nocapture
```

### Optional HDR AVIF comparison

Use a folder with opaque 10-bit AVIFs tagged BT.709 PQ, BT.2020 PQ or BT.2020 HLG, without an ICC profile. This check requires at least one matching file. It verifies that the optimized path ran and compares every output byte with heifer’s standard SDR conversion.

```powershell
$env:ULTRAPXL_HDR_DIR = 'D:\Photos\PQ AVIF samples'
cargo test --release --locked -p ultrapxl-image --lib hdr_pixels_match_reference -- --ignored --nocapture
```

### Optional camera corpus

Use the [RAW setup](README.md#camera-raw-setup) first. Choose a folder containing supported camera files and run the full decoder and preview check. This test validates output, cancellation boundaries and the allocation budget on local data.

```powershell
$env:ULTRAPXL_RAW_CORPUS = 'D:\Photos\Camera samples'
cargo test --release --locked -p ultrapxl-image --lib camera_corpus -- --ignored --nocapture
```

For a byte comparison against the stock LibRaw DLL, set `$env:ULTRAPXL_RAW_PARITY = '1'` before the test. This extra pass holds the first frame while developing the second one. Clear the variable after testing.

## Report a problem

Include the version or commit, Windows build, image format and pixel dimensions. Describe how to reproduce the issue, what you expected and what appeared. For navigation bugs, distinguish taps, held keys, mouse wheel and slideshow. Include the speed setting, file order and whether you reversed direction.

For a visual problem, mention Fit versus 100%, display scaling, rotation and transparency. For performance, include CPU, GPU, RAM, storage type, refresh rate and the metric you measured. A private working set sample and a peak total working set describe different things.

Prefer a synthetic or redistributable sample. Check photos, EXIF metadata, screenshots, paths and logs for private details before sharing. Use disposable copies for Recycle Bin tests.

## Review a change

- Keep changes focused. Follow the [crate boundaries](docs/architecture.md#dependency-rules) and include a regression test for the behavior that changed.
- Keep full-resolution inspection, ordered navigation and source-file safety intact. Document any extra CPU, memory or GPU cost alongside timing improvements.
- Update the user instructions and changelog when behavior changes. Record benchmark conditions and limitations with any new performance claim. Keep local reports and builds under `target\`.

## Before publication

- [ ] Select a project license, include its text and align the three crate manifests and contribution instructions.
- [ ] Review dependency licenses, third-party notices and the provenance of bundled fixtures and assets. Include the appropriate notices with the chosen distribution.
- [ ] Confirm the project name, public reporting channel and release location. Review tracked files and history for personal data before making them public.
- [ ] For a binary release, verify the supported Windows versions on clean machines, including an integrated GPU. Document installation, removal and any outstanding compatibility issues.

To inspect dependencies, the following commands show the locked tree and the license fields that external packages declare. Review the actual package files when preparing notices.

```powershell
cargo tree --workspace --locked
$metadata = cargo metadata --format-version 1 --locked | ConvertFrom-Json
$metadata.packages | Where-Object { $_.source } | Sort-Object name, version | Format-Table name, version, license, license_file
```

The workspace uses `publish = false` to disable publishing its crates to a package registry. Project licensing is a separate decision.
