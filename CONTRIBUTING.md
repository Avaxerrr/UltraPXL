# Working on UltraPXL

[Project home](README.md) · [Architecture](docs/architecture.md) · [Verification](docs/verification.md) · [Changelog](CHANGELOG.md)

UltraPXL is a Windows photo viewer licensed under the [MIT License](LICENSE). By submitting a contribution, you agree to license your original work under the same terms. Identify any third-party code or assets you include and provide their source and license.

## Build on Windows

Install stable Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ Build Tools and a Windows SDK with the resource compiler (`rc.exe`). The development build used Rust 1.100.0, Visual Studio 2022 Build Tools and Windows SDK 10.0.26100.0. Minimum versions have yet to be established.

From the repository root in PowerShell, build the executable and open a [bundled test image](crates/ultrapxl-image/tests/fixtures/grid.png).

```powershell
cargo build --release --locked
.\target\release\UltraPXL.exe .\crates\ultrapxl-image\tests\fixtures\grid.png
```

Launch `.\target\release\UltraPXL.exe` without arguments for an empty window. To open a different image, pass its path in quotes. The [build script](crates/ultrapxl-desktop/build.rs) generates the icon and embeds Windows resources.

### Video setup

The same optional runtime enables [audio playback](docs/interface.md#audio-playback). For the generated [audio checks](docs/verification.md#local-audio-playback), run `.\tools\Test-Audio.ps1 -FFmpeg 'C:\Tools\ffmpeg.exe'` in PowerShell 7 with a recent full FFmpeg build. The test writes synthetic fixtures under `target`, routes test tones to null or file output and checks rapid closes of the release viewer using digital silence. Add `-EnduranceSeconds 300` to log a silent playback run, or `-ExtraFormats 'C:\Samples\Audio'` to include your own seekable APE, TAK, MPC and AMR samples longer than three seconds in the null-output test. Keep generated files and external samples out of the distribution.

For Windows x64, build the release and install 7-Zip. Run the [video setup script](tools/Install-Video.ps1) once from this checkout. In a portable preview run `.\Install-Video.ps1` from the extracted directory before installing or copying the viewer. Use `-SevenZip` to specify a different 7z.exe path and `-Release` to point to another built folder.

```powershell
.\tools\Install-Video.ps1
.\tools\Test-Video.ps1 -FFmpeg 'C:\Tools\ffmpeg.exe'
```

The second command is optional. It needs FFmpeg with the encoders in the script. It creates silent test files under `target` and runs a dedicated release test against the real player. Add `-SwitchRounds 6` to open, seek and play 108 clips on one connection, reversing direction after each pass. This playback test uses FFmpeg only to generate fixtures. See [video verification](docs/verification.md#local-video-playback).

Setup checks SHA-256 for a pinned [mpv Windows build](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-21-af4a2cd749), its executable and two upstream notices. Keep the entire `video` folder beside UltraPXL. Close the viewer and move that folder aside to remove or replace it. The installer copies a prepared folder and records the files for removal. Explorer registration continues to advertise image extensions only.

The portable packager includes the setup script and leaves the third-party executable out of the ZIP. UltraPXL uses the [mpv JSON interface](https://mpv.io/manual/master/#json-ipc) of a separate program. The [upstream copyright file](https://github.com/mpv-player/mpv/blob/af4a2cd749/Copyright) describes GPL-2.0-or-later as the default. Treat this build as GPL software. Review corresponding source, dependency licenses and notices before any redistribution. The local setup is for end users and testing.

### Quick Edit setup

For video and audio editing and optional image encoders, install a trusted standalone Windows x64 build of FFmpeg. Install [mpv](#video-setup) first if you plan to use playback. Its installer expects an empty destination with no existing `video` directory.

```powershell
.\tools\Install-Editor.ps1 -FFmpeg 'C:\Tools\ffmpeg.exe'
.\tools\Install-Editor.ps1 -FFmpeg 'C:\Tools\ffmpeg.exe' -Release .\target\debug
```

The [local setup script](tools/Install-Editor.ps1) copies the supplied executable, optionally checks its digest with `-Sha256` before running it, and verifies its `-version` response. It makes no downloads. Use a full static build with your chosen codecs and filters. The script copies no supporting DLLs. Available encoders vary by build. Run `.\target\release\video\ffmpeg.exe -hide_banner -encoders` to inspect a local installation. Run `.\tools\Test-Editor.ps1` from the checkout to check native editing with generated silent media or use `-PhotoOnly` without optional runtimes. For upgrades, close UltraPXL and move the old `video\ffmpeg.exe` aside first.

The ZIP packager and per-user installer both exclude FFmpeg. Run the setup script separately after installation with `-Release` pointing to the folder containing the installed `UltraPXL.exe`. Remove the local FFmpeg copy separately when uninstalling. Retain the source and notices for your build and review its license, codec dependencies and distribution terms before sharing a runtime.

### Camera RAW setup

For the optional Windows x64 decoder, run the [setup script](tools/Install-LibRaw.ps1) from the project root. It verifies the pinned LibRaw 0.22.3 archive and places the runtime and notices in the Cargo output directories. This is a separate download. For offline setup pass `-Archive` with the path to the same Win64 ZIP.

```powershell
pwsh -NoProfile -File .\tools\Install-LibRaw.ps1
```

For faster development, add `-Parallel` to the setup command. This also builds `libraw-parallel.dll` from the same source using Visual Studio x64 C++ tools. UltraPXL normally uses up to four threads. It can use eight with at least 12 available logical processors, 8 GiB each of available RAM and commit headroom, and memory load below 75%. Parallel development can temporarily use more RAM. Without the optional DLL or the Microsoft OpenMP runtime, UltraPXL uses the stock DLL. To switch back to the stock implementation, close UltraPXL and move `libraw-parallel.dll` out of `raw`.

Keep the `raw` directory beside `UltraPXL.exe` when copying the viewer. LibRaw loads on demand and needs the Microsoft Visual C++ runtime. The app also works without it. In that case Windows handles camera formats where a suitable codec is installed.

For details on camera previews and development, see [Camera RAW](docs/formats.md#camera-raw).

## Set up a checkout

The [Windows checks](.github/workflows/windows.yml) run on pull requests to `main` and can be started manually from GitHub Actions. They cover formatting, Clippy, debug and release tests, and a release build. Run the native navigation, hardware and optional codec checks locally.

Follow the [Windows build instructions](#build-on-windows). Run commands from the repository root in PowerShell. If you installed Rust using rustup, `rustup component add rustfmt clippy` installs the formatting and lint tools. Check `rustc -Vv` for the `x86_64-pc-windows-msvc` host. A missing `link.exe` or `rc.exe` usually points to the C++ toolchain or Windows SDK.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --release --locked
cargo build --release --locked
.\tools\Test-UltraPXL.ps1 -Executable .\target\release\UltraPXL.exe -Rounds 1
```

Add `-Features` to the last command to exercise the mixed animation gallery, shortcut remapping, side arrows, double-click Fit, thumbnail and information toggles, and slideshow. The last command runs the [native navigation test](tools/Test-UltraPXL.ps1) with isolated settings. Expect 16 ordered steps at each of 65, 100 and 150 ms. The test uses a hidden window. Check visible pacing, focus, DPI transitions and fullscreen on a real display separately.

### Optional endurance run

Run the native navigation harness in a hidden window with isolated preferences. The default endurance run browses eight still and animated fixtures forward and backward for eight hours. It checks the window title at each step and closes the test process on failure. The CSV records elapsed seconds, selection count, interval CPU usage as a percentage of total logical CPU capacity, current and peak working set, private commit, handles, threads, current and peak GDI objects, USER objects and system-wide kernel pool sizes. The hidden test window uses the thumbnail strip and RAM display. System pools include other applications and drivers. Correlate changes with per-process counts and a repeat run before attributing any increase to UltraPXL. A final sample follows five seconds on the first still. Supply a new report filename or omit `-Report` to generate a unique name in the working directory.

```powershell
.\tools\Test-UltraPXL.ps1 -Executable .\target\release\UltraPXL.exe -Endurance -Report .\target\endurance.csv
```

For a smoke test append `-DurationSeconds 30 -SampleSeconds 5`. The default sampling interval is 60 seconds. Compare counters after startup to identify persistent growth. This checks selection order and process health. Visible frame timing, pixel fidelity and large-image memory require separate tests.

## Package a portable preview

Build the locked release first. If you want the optional camera runtime, [prepare LibRaw](#camera-raw-setup) before packaging. Run the [packager](tools/Package-UltraPXL.ps1) from 64-bit PowerShell with a new ZIP filename.

```powershell
.\tools\Package-UltraPXL.ps1 -OutputPath .\target\UltraPXL-preview.zip
Expand-Archive -LiteralPath .\target\UltraPXL-preview.zip -DestinationPath .\target\preview
.\tools\Install-UltraPXL.ps1 -Test -Source .\target\preview
.\tools\Test-UltraPXL.ps1 -Executable .\target\preview\UltraPXL.exe -Features -Rounds 1
```

The archive includes the viewer, installer, `LICENSE`, `THIRD-PARTY.txt` and the optional `raw` runtime and its notices. It uses an explicit list of files. The inventory includes build dependencies, Cargo license fields and top-level notice texts from the locked Windows dependency graph. Review missing texts, bundled native code, assets and nested notices separately [before publication](#before-publication).

The `alloc-stdlib 0.2.4` crate archive omits its top-level license. The [license at its source revision](https://github.com/dropbox/rust-alloc-no-stdlib/blob/ae42d22078b98549e987d2f03d12df7b984fde47/LICENSE) matches the text included under `alloc-no-stdlib 2.0.4` in `THIRD-PARTY.txt` byte for byte. Recheck this when updating either dependency.

## Publish a Windows release

The [Windows release workflow](.github/workflows/release.yml) separates testing from publishing. A regular push to `main` does not publish a release.

1. Update the versions in the three crate manifests and refresh `Cargo.lock`. Update the changelog, README and product guide. Run the [Windows checks](#set-up-a-checkout) and review the [publication checklist](#before-publication).
2. Push the reviewed commit to GitHub. For a dry run choose **Actions → Windows release → Run workflow** on that commit’s branch. Download the `windows-x64` artifact to inspect the tested ZIP and its checksum. Manual runs never publish.
3. To publish, create an annotated tag on the reviewed commit and push that tag. For version 0.1.26, with the reviewed commit checked out, use the following commands.

```powershell
git tag -a v0.1.26 -m "UltraPXL 0.1.26"
git push origin refs/tags/v0.1.26
```

Use a new `vMAJOR.MINOR.PATCH` tag matching the desktop crate for each release. The Windows job checks the version, builds and tests the locked workspace, prepares LibRaw, then runs the installer and viewer checks against the extracted ZIP. A separate publish job verifies the checksum, checks for a newer or equal release and publishes the two files using GitHub’s built-in token. Only the publish job requests `contents: write`.

Verify the ZIP and `.sha256` attachments on [Releases](https://github.com/Avaxerrr/UltraPXL/releases). Use **About UltraPXL → Check for updates** on the released build and on an older build with update support. The first should report a match and the second should offer the newer version.

## Per-user installation and testing

The [optional installer](tools/Install-UltraPXL.ps1) accepts a Windows x64 release folder. Include the script next to `UltraPXL.exe` in the portable ZIP. From a checkout it defaults to `target\release`. In the extracted ZIP run the same commands without the `tools\` prefix. Use 64-bit PowerShell with script execution allowed by your local policy.

```powershell
# Choose one install command.
pwsh -NoProfile -File .\tools\Install-UltraPXL.ps1
pwsh -NoProfile -File .\tools\Install-UltraPXL.ps1 -Register
```

The installer copies the viewer and uninstaller into `%LOCALAPPDATA%\Programs\UltraPXL`, adds a Start menu shortcut and creates a per-user uninstall entry. If `raw\libraw.dll` is present, the installer requires the accompanying notices and copies the parallel DLL when available. Use `-Source` to select a different release folder. Existing installations, conflicting registrations and existing shortcuts block installation.

The optional `-Register` switch lists supported extensions in [Open with](https://learn.microsoft.com/en-us/windows/win32/shell/fa-file-types) and advertises the viewer in [Default apps](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-default-apps-settings). Choose any desired defaults in Windows Settings. Registration leaves existing default choices untouched.

Close the viewer before removing or upgrading. Use Installed apps or run the installed script. Uninstallation preserves preferences, unrelated files, modified payloads and unrelated registry values. Inspect any leftovers before reinstalling.

```powershell
pwsh -NoProfile -File "$env:LOCALAPPDATA\Programs\UltraPXL\Install-UltraPXL.ps1" -Uninstall
```

Run the following check **from a checkout** after building. It compares the installer list with the viewer's regular and camera extension tables. It exercises plain installation, registration conflicts, quoted paths, existing file associations, shortcuts and removal in a temporary folder and a private, randomly named registry test branch. It does not register a viewer with Explorer. Validate actual shell menus and removal on a clean Windows account before publishing.

```powershell
pwsh -NoProfile -File .\tools\Install-UltraPXL.ps1 -Test -Source .\target\release
```

## Choose a focused check

| Change | Where to start | What to verify |
| --- | --- | --- |
| Order, zoom or memory policy | `cargo test --locked -p ultrapxl-core` | Natural order, bounds, rotation, zoom anchor and cache limits |
| Decoder or format | `cargo test --locked -p ultrapxl-image` | Dimensions, oriented pixels, alpha, failed input and cancellation |
| Rendering, input or scheduling | `cargo test --locked -p ultrapxl-desktop` | Late completions, tap order, release, device fallback and texture updates |
| Startup or browsing speed | [Benchmark example](docs/verification.md#benchmark-example) and [comparison procedure](docs/verification.md#benchmark-mode) | Compare the same files and build profile, with matching dwell and navigation order |

The [five basic test images](crates/ultrapxl-image/tests/fixtures) are tiny grids. They make the basic checks reproducible without downloading photographs. They cannot establish performance on large files. Separate [still fixtures](crates/ultrapxl-image/tests/still) and [animation fixtures](crates/ultrapxl-image/src/animation/fixtures) exercise the extended decoders. The regular suite compares the grids with WIC. The ignored [corpus test](docs/verification.md#reference-pixel-check) accepts your own local reference images.

### Optional navigation stress tests

```powershell
cargo test --release --locked -p ultrapxl-desktop stress_ -- --ignored --nocapture --test-threads=1
```

These checks exercise 11,000 worker transitions with simulated presentation and a 100,001-entry synthetic gallery. Use the native endurance harness for timed window testing. The synthetic gallery does not include filesystem enumeration time.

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

For high precision, include a tagged test ramp with highlights above SDR white. The first test reads the linear samples. The second draws to a hidden floating-point swap chain, compares pixels before presentation, then switches back to SDR. It runs even if Windows HDR is disabled and reports that state. It cannot measure the actual panel.

```powershell
cargo test --release --locked -p ultrapxl-image --lib linear_hdr_keeps_highlights -- --ignored --nocapture
cargo test --release --locked -p ultrapxl-desktop precision_swap_chain -- --ignored --nocapture
```

### Optional camera corpus

Use the [RAW setup](#camera-raw-setup) first. Choose a folder containing supported camera files and run the full decoder and preview check. This test validates output, cancellation boundaries and the allocation budget on local data.

```powershell
$env:ULTRAPXL_RAW_CORPUS = 'D:\Photos\Camera samples'
cargo test --release --locked -p ultrapxl-image --lib camera_corpus -- --ignored --nocapture
```

For a byte comparison against the stock LibRaw DLL, set `$env:ULTRAPXL_RAW_PARITY = '1'` before the test. This extra pass holds the first frame while developing the second one. Clear the variable after testing.

### RAW browsing and reversals

The desktop worker test needs an absolute path to a local folder containing only supported LibRaw files, at least three. It follows the default natural sort and checks the selected file on both legs. Use a dedicated directory for the test binary and a copy of the same `raw` directory used by the release viewer. This keeps DLL loading relative to the executable.

```powershell
$env:ULTRAPXL_RAW_ROUTE = 'D:\Photos\Camera samples'
$testDir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
$artifacts = cargo test --release --locked -p ultrapxl-desktop --no-run --message-format=json |
    ForEach-Object { ConvertFrom-Json $_ } | Where-Object { $_.executable -and $_.profile.test }
Copy-Item -LiteralPath $artifacts.executable -Destination "$testDir\viewer-test.exe"
Copy-Item -LiteralPath .\target\release\raw -Destination $testDir -Recurse
& "$testDir\viewer-test.exe" camera_route_timings --ignored --nocapture
$env:ULTRAPXL_RAW_RAPID = '1'
& "$testDir\viewer-test.exe" camera_route_timings --ignored --nocapture
Remove-Item Env:ULTRAPXL_RAW_RAPID
```

The first run waits for full development on each file. The second simulates an advance 65 ms after receiving a preview and waits for the full image at the end. The timings include worker delivery and test polling. They exclude rendering and display latency.

## Report a problem

Include the version or commit, Windows build, image format and pixel dimensions. Describe how to reproduce the issue, what you expected and what appeared. For navigation bugs, distinguish taps, held keys, mouse wheel and slideshow. Include the speed setting, file order and whether you reversed direction.

For a visual problem, mention Fit versus 100%, display scaling, rotation and transparency. For performance, include CPU, GPU, RAM, storage type, refresh rate and the metric you measured. A private working set sample and a peak total working set describe different things.

Prefer a synthetic or redistributable sample. Check photos, EXIF metadata, screenshots, paths and logs for private details before sharing. Use disposable copies for Recycle Bin tests.

## Review a change

- Keep changes focused. Follow the [crate boundaries](docs/architecture.md#dependency-rules) and include a regression test for the behavior that changed.
- Keep full-resolution inspection, ordered navigation and source-file safety intact. Document any extra CPU, memory or GPU cost alongside timing improvements.
- Update the user instructions and changelog when behavior changes. Record benchmark conditions and limitations with any new performance claim. Keep local reports and builds under `target\`.

## Before publication

- [x] Include the MIT license in the repository, portable ZIP and installation. Use the same license in all three crates and contribution instructions.
- [ ] Review dependency licenses, third-party notices and the provenance of bundled fixtures and assets. Include the appropriate notices with the chosen distribution.
- [ ] Confirm the project name, public reporting channel and release location. Review tracked files and history for personal data before making them public.
- [ ] For a binary release, verify the supported Windows versions on clean machines, including an integrated GPU. Document installation, removal and any outstanding compatibility issues.

To inspect dependencies, the following commands show the locked tree and the license fields that external packages declare. Review the actual package files when preparing notices.

```powershell
cargo tree --workspace --locked
$metadata = cargo metadata --format-version 1 --locked | ConvertFrom-Json
$metadata.packages | Where-Object { $_.source } | Sort-Object name, version | Format-Table name, version, license, license_file
```

The workspace uses `publish = false` to disable publishing its crates to a package registry.
