# UltraPXL

**A native Windows viewer for photos, video and music, with quick edits built in.**

Open a folder and start browsing. Compare two shots at full resolution, scrub a video to find a frame, or listen to an album while you work. UltraPXL works offline without an account, a library import or a background indexing service.

**Windows 10 and 11 x64** · [Get started](#get-started) · [Formats](docs/formats.md) · [Keyboard shortcuts](docs/interface.md#input-defaults) · [Privacy](PRIVACY.md)

![UltraPXL displaying the center of the Milky Way with its compact photo toolbar and zoom controls](docs/screenshots/viewer.png)

*Image credit — [NASA/JPL-Caltech, Stars Gather in “Downtown” Milky Way](https://www.jpl.nasa.gov/news/stars-gather-in-downtown-milky-way/).*

## Get started

**0.2.0 preview** · [Windows releases](https://github.com/Avaxerrr/UltraPXL/releases) · [Build from source](CONTRIBUTING.md#build-on-windows)

Until the first release is published, use the source build. Both complete editions include RAW decoding, playback and editing tools.

| Edition | How to run it | Settings and updates |
| --- | --- | --- |
| **Setup** | Run `UltraPXL-0.2.0-Setup-x64.exe`. Choose **Just me** or **All users**, shortcuts and **Open with** file types. | Each account has its own settings. Just me supports verified updates on exit. All users requires an administrator to install and update. |
| **Portable** | Extract all of `UltraPXL-0.2.0-Portable-x64.zip` to a writable folder and run `UltraPXL.exe`. | Settings stay in the adjacent `Data` folder. Updates are manual. |

Both downloads include the runtime files needed for camera RAW. Keep the `raw` and `video` folders beside the viewer. To change install scope, uninstall the previous copy first. Your personal settings stay in place.

Drag a file into the window or press **Ctrl+O**. Use **F1** for shortcuts and **Ctrl+,** for settings. File associations never remove features. Windows leaves default app choices to you.

Photos open in separate windows. Opening a video or song from Explorer reuses its player. Adjust each media type in **Settings → Window behavior**, or hold **Shift** for a separate window. [How window reuse works](docs/interface.md#opening-files-and-reusing-windows)

Select file types during setup to enable **Edit with UltraPXL** in Explorer. Audio tracks also get **Play with UltraPXL** and **Add to UltraPXL queue**. On Windows 11, look under **Show more options**.

## One window for your media

| | What you can do |
| --- | --- |
| [Photos](docs/interface.md#browsing-a-folder) | Hold **←** or **→** to browse in order. Press **Ctrl+1** for actual pixels or **C** to compare two images with linked zoom and pan. Inspect colors, EXIF and a histogram. |
| [Video](docs/interface.md#video-playback) | Hover or drag the timeline to preview frames. Switch tracks, adjust subtitles, loop a section or use **F8** for picture in picture. First playback starts muted. Press **M** for sound. |
| [Audio](docs/interface.md#audio-playback) | Drop tracks or a local playlist. Press **Q** for the queue, **E** for the equalizer, **L** for lyrics and **F8** for the mini player. Music continues when minimized. |
| [Quick Edit](docs/interface.md#quick-edit) | Press **Ctrl+Shift+E** to crop and adjust a photo, mark up a screenshot, trim a clip or extract audio. **Save edits** keeps a small `.upxl` project tied to the original. **Export** writes a separate file. |

Open JPEG, PNG, WebP, GIF, TIFF, HEIC, AVIF, JPEG XL, SVG, camera RAW, MP4, MKV, WebM, MP3, FLAC, WAV and more. [Format notes](docs/formats.md) cover codec combinations, preview-only formats and hardware limits.

## Lightweight for everyday viewing

UltraPXL uses Rust, Win32 and Direct2D. The preview viewer executable is about **15.7 MiB**. The complete Windows payload is about **248 MiB** before installer maintenance files, mostly separate media engines. Browsing a folder of photos doesn't start a video player or an export process.

- Nearby images preload in the background. Under memory pressure UltraPXL reduces that work first, preserving full-resolution inspection and folder order.
- A 50 MP photo alone can require about 191 MiB for a single decoded buffer. Large images, video and exports require more memory than an idle window.
- On one Windows machine, a ten-photo forward-and-back test measured about **101 ms** median wait plus Fit drawing time across 57 selections, including images up to 90 MP. [See the method, memory use and limits](docs/verification.md#distribution-preview).

## Privacy and control

No ads, usage analytics, media uploads or account requirement. The **Just me** installation checks GitHub for updates. Switch to manual checks in **More → About UltraPXL**. All users and portable copies check only when asked. [What stays local and when the app connects](PRIVACY.md).

## Project

[Contributing](CONTRIBUTING.md) · [Architecture](docs/architecture.md) · [Color management](docs/color-management.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md)

UltraPXL is [MIT licensed](LICENSE). Thanks to the developers of [LibRaw](https://www.libraw.org/), [mpv](https://mpv.io/), [FFmpeg](https://ffmpeg.org/) and the Rust libraries behind the viewer. Third-party programs and libraries retain their own licenses. The Windows setup uses SetupWeave.
