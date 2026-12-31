# UltraPXL

[![Latest release](https://img.shields.io/github/v/release/Avaxerrr/UltraPXL?color=1465df)](https://github.com/Avaxerrr/UltraPXL/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Avaxerrr/UltraPXL/total)](https://github.com/Avaxerrr/UltraPXL/releases)
[![Windows checks](https://github.com/Avaxerrr/UltraPXL/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/Avaxerrr/UltraPXL/actions/workflows/windows.yml)
[![MIT license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**Browse photos, play video and music, and make quick edits in one native Windows app.**

Open a file and start browsing its folder. Compare two shots at full resolution, scrub a video to find a frame, or listen to an album while you work. UltraPXL works offline without an account, a library import or a background indexing service.

**[Download Windows installer · 89.7 MiB](https://github.com/Avaxerrr/UltraPXL/releases/download/v0.2.0/UltraPXL-0.2.0-Setup-x64.exe)** &nbsp; · &nbsp; **[Download portable ZIP · 100.1 MiB](https://github.com/Avaxerrr/UltraPXL/releases/download/v0.2.0/UltraPXL-0.2.0-Portable-x64.zip)**

**Windows 10 and 11 x64** · [Website](https://avaxerrr.github.io/UltraPXL/) · [Get started](#get-started) · [Formats](docs/formats.md) · [Keyboard shortcuts](docs/interface.md#input-defaults) · [Privacy](PRIVACY.md)

![UltraPXL displaying a mountain sunrise with the photo toolbar and zoom controls](docs/screenshots/photo.webp)

| [Video](docs/interface.md#video-playback) | [Audio](docs/interface.md#audio-playback) | [Quick Edit](docs/interface.md#quick-edit) |
| :---: | :---: | :---: |
| ![Surf clip with the playback timeline](docs/screenshots/video.webp) | ![Music player with album art and queue controls](docs/screenshots/audio.webp) | ![Photo adjustment controls and preview](docs/screenshots/edit.webp) |

*Captured in UltraPXL v0.2.0 with AI-generated sample imagery and a silent demo track.*

## Get started

**v0.2.0** · [Release notes and checksums](https://github.com/Avaxerrr/UltraPXL/releases/tag/v0.2.0) · [Build from source](CONTRIBUTING.md#build-on-windows)

**Testing the next version?** [0.3.0 Beta 1](https://github.com/Avaxerrr/UltraPXL/releases/tag/v0.3.0-beta.1) is an optional preview. Download it manually from 0.2.0. In the beta, open **Settings → About → Version and updates** to [include future previews](docs/interface.md#about-and-updates).

Choose one download. Both editions include camera RAW decoding, playback and editing tools.

| Edition | How to run it | Settings and updates |
| --- | --- | --- |
| **Setup** | Run `UltraPXL-0.2.0-Setup-x64.exe`. Choose **Just me** or **All users**, shortcuts and **Open with** file types. | Each account has its own settings. Just me supports verified updates on exit. All users requires an administrator to install and update. |
| **Portable** | Extract all of `UltraPXL-0.2.0-Portable-x64.zip` to a writable folder and run `UltraPXL.exe`. | Settings stay in the adjacent `Data` folder. Updates are manual. |

Keep the `raw` and `video` folders beside the viewer. To change install scope, uninstall the previous copy first. Your personal settings stay in place.

Windows may show an **unknown publisher** warning. The binaries have no Authenticode signature. You can check your download against the matching `.sha256` file on the release page. The automatic updater verifies the installer using its separate `.sig` file.

Drag a file into the window or press **Ctrl+O**. Use **F1** for shortcuts and **Ctrl+,** for settings. File associations never remove features. Windows leaves default app choices to you.

Photos open in separate windows. Opening a video or song from Explorer reuses its player. Adjust each media type in **Settings → Window behavior**, or hold **Shift** for a separate window. [How window reuse works](docs/interface.md#opening-files-and-reusing-windows)

Select file types during setup to enable **Edit with UltraPXL** in Explorer. Audio tracks also get **Play with UltraPXL** and **Add to UltraPXL queue**. On Windows 11, look under **Show more options**.

## One window for your media

| | What you can do |
| --- | --- |
| [Photos](docs/interface.md#browsing-a-folder) | Hold **←** or **→** to browse in order. Press **Ctrl+1** for actual pixels or **C** to compare two images with linked zoom and pan. Inspect colors, EXIF and a histogram. |
| [Video](docs/interface.md#video-playback) | Hover or drag the timeline to preview frames. Switch tracks, adjust subtitles, loop a section or use **F8** for picture in picture. New profiles start at 80% volume with sound on. Press **M** to mute or unmute. |
| [Audio](docs/interface.md#audio-playback) | Drop tracks or a local playlist. Press **Q** for the queue, **E** for the equalizer, **L** for lyrics and **F8** for the mini player. Music continues when minimized. |
| [Quick Edit](docs/interface.md#quick-edit) | Press **Ctrl+Shift+E** to crop and adjust a photo, mark up a screenshot, trim a clip or extract audio. **Save edits** keeps a small `.upxl` project tied to the original. **Export** writes a separate file. |

Open JPEG, PNG, WebP, GIF, TIFF, HEIC, AVIF, JPEG XL, SVG, camera RAW, MP4, MKV, WebM, MP3, FLAC, WAV and more. [Format notes](docs/formats.md) cover codec combinations, preview-only formats and hardware limits.

## Lightweight for everyday viewing

UltraPXL uses Rust, Win32 and Direct2D. In v0.2.0 the viewer executable is **16.7 MiB**. The extracted portable package is **249.1 MiB** including the media tools. Browsing a folder of photos doesn't start a video player or an export process.

- Nearby images preload in the background. Under memory pressure UltraPXL reduces that work first, preserving full-resolution inspection and folder order.
- A 50 MP photo alone can require about 191 MiB for a single decoded buffer. Large images, video and exports require more memory than an idle window.
- On one Windows machine, a v0.2.0 preview took about **101 ms** at the median to load and draw a photo in Fit mode. The test covered 57 selections across ten photos up to 90 MP. The process working set peaked at **555.5 MiB** during that run. [See the method and limits](docs/verification.md#distribution-preview).

## Privacy and control

No ads, usage analytics, media uploads or account requirement. The **Just me** installation checks GitHub for updates. Switch to manual checks in **More → Help → About UltraPXL**. All users and portable copies check only when asked. [What stays local and when the app connects](PRIVACY.md).

## Project

[Contributing](CONTRIBUTING.md) · [Architecture](docs/architecture.md) · [Color management](docs/color-management.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md)

UltraPXL is [MIT licensed](LICENSE). Thanks to the developers of [LibRaw](https://www.libraw.org/), [mpv](https://mpv.io/), [FFmpeg](https://ffmpeg.org/) and the Rust libraries behind the viewer. Third-party programs and libraries retain their own licenses. The Windows setup uses SetupWeave.
