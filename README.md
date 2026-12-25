# UltraPXL

**A fast, lightweight photo viewer for Windows, written in Rust.**

UltraPXL brings the simplicity of classic Windows Photo Viewer to a modern interface. Open a photo and browse its folder without importing a library.

[Get started](#get-started) · [Features](#features) · [Documentation](#documentation) · [Contributing](CONTRIBUTING.md)

![UltraPXL in dark mode displaying the center of the Milky Way with its compact photo toolbar and zoom controls](docs/screenshots/viewer.png)

*Image credit — [NASA/JPL-Caltech, Stars Gather in “Downtown” Milky Way](https://www.jpl.nasa.gov/news/stars-gather-in-downtown-milky-way/).*

## Features

- **Speed** — Hold **←** or **→** to browse in order while UltraPXL preloads nearby photos.
- **Efficiency** — When memory runs low, UltraPXL scales back preloading and keeps the current photo at full resolution.
- **Image fidelity** — Inspect actual pixels with **Ctrl+1** or compare photos side by side with **C**. Viewing and rotating leave the originals untouched.

## Supported formats

JPEG, PNG, WebP, GIF, TIFF, HEIC, AVIF, JPEG XL, camera RAW, and more. See [format support and limits](docs/formats.md) for animations, HDR, and preview-only formats.

## Get started

**0.1.26 preview · Windows 10 and 11 x64**

Download the Windows ZIP from [Releases](https://github.com/Avaxerrr/UltraPXL/releases) and extract the entire folder, or [build from source](CONTRIBUTING.md#build-on-windows).

Run `UltraPXL.exe` and drop in a photo. Double-click to fit the image, press **Ctrl+,** for [photo, video and audio settings](docs/interface.md#settings), press **F1** for shortcuts, or open [⋯ → About UltraPXL](docs/interface.md#about-and-updates) to check for updates.

## Quick Edit in the development build

Open a local photo, video or track and select the pencil or press **Ctrl+Shift+E**. [Quick Edit](docs/interface.md#quick-edit) can crop, adjust and mark up a photo, trim a recording, extract sound or export a different format. **Save edits** writes a small `.upxl` project that needs the original. **Export** makes an independent copy. For audio, video and some image outputs, see the [optional FFmpeg setup](CONTRIBUTING.md#quick-edit-setup).

## Audio playback in the development build

Open a song or drop several tracks into UltraPXL. The [audio player](docs/interface.md#audio-playback) uses the same [optional mpv setup](CONTRIBUTING.md#video-setup) as video. It builds a queue without importing a library and keeps playing when minimized. Press **Q** for the queue, **Ctrl+F** to search, **Ctrl+S** to save a playlist, **E** for the equalizer, **L** for lyrics and **F8** for the mini player. See [audio formats and playlist limits](docs/formats.md#local-audio).

## Video playback in the development build

Build from this checkout and run `.\tools\Install-Video.ps1` once to add the [optional mpv player](CONTRIBUTING.md#video-setup). Keep the `video` folder beside `UltraPXL.exe`. This feature is newer than the 0.1.26 download.

Open or drop a [local video](docs/formats.md#local-video). Playback starts muted on first use. Press **M** for sound, **Space** to pause or replay, **J / L** to seek and **Left / Right** to browse the folder. Hover over the timeline to preview a frame or drag to scrub. Click elapsed time for milliseconds, right-click a circular arrow to set the skip interval, hover over the speaker for volume and click the speed label to enter a precise rate. Copy a frame with **Ctrl+C** or save it with **Ctrl+S**. Press **F8** for picture in picture or **Q** to mark a repeating segment. The **⋯** menu includes chapters, subtitle appearance, timing adjustments, decoder selection, optional resume, continuous playback and [picture controls](docs/interface.md#video-playback).

## Documentation

[Controls and settings](docs/interface.md#input-defaults) · [Color management](docs/color-management.md) · [Architecture](docs/architecture.md) · [Performance tests](docs/verification.md) · [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE). Third-party components retain their own licenses.
