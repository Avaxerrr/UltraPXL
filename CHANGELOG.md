# UltraPXL changelog

[Project home](README.md) · [Roadmap](docs/product.md) · [Test methods](docs/verification.md)

The repository history groups 0.1.2 through 0.1.4 in one commit.

## Unreleased

- Keep Quick Edit’s width, height and proportions lock in sync when resizing photos and videos. Switching between width and height now clears the previous dimension to show automatic sizing.

## 0.3.0

- Keep right-click menu shortcuts in a separate column and use consistent focus and selection styles across Settings, Quick Edit and playback dialogs.
- Match the audio and video playback icons and volume boost indicator. Mark zero on the player equalizer and keep selected rows readable in Windows contrast themes.
- Show hours in Quick Edit for long tracks and clips.

- Keep the Quick Edit playhead and time readout in sync with audio and video previews. Stop at the current position, skip removed sections and replay from the beginning of the selection when it ends.

- Preserve HLG or PQ HDR when editing video into MP4, MOV, MKV or WebM. Quick Edit offers an explicit SDR conversion, previews in SDR and warns when edits remove Dolby Vision. Compatible MP4 and MKV stream copies now check for Dolby Vision signaling.
- Fall back to software when the selected NVIDIA encoder cannot start with the requested video settings.
- Fix Quick Edit reporting missing video dimensions for MOV files with grouped tracks. Portrait clips now open with the correct orientation.
- Start video playback at 80% volume with sound on in new profiles. Preserve saved volume and mute choices.
- Blend scrollbars into the shortcut lists, Settings help and licenses. The rounded thumb widens on hover and uses the accent color while dragging.
- Read Settings help and licenses in the selected theme. Scroll through long sections, select text and copy it with Ctrl+C.
- Reduce repaint time when switching Settings pages or toggling a switch.
- Open Settings faster by creating hidden Video and Audio controls on the first visit to each page.
- Fix Tab getting stuck in an open audio panel. Playback hints now show your assigned shortcuts.
- Match the F1 guide to the shortcut list in Settings. Reserve space for key combinations and shorten long action names when needed.
- Use the same focus underline, section headings and primary button feedback in Settings and Quick Edit.
- Show media types such as PNG image, MP4 video and FLAC audio in Explorer. Older Windows defaults keep working with a category label.
- Show actions and assigned keys together. Select an action and press the desired shortcut to record it.
- Move **Reset section** and **Reset shortcuts** beside **Help** at the top of the settings page they affect.
- Use the same Windows scrollbar theme in Settings, Quick Edit and the F1 guide to prevent flashes when hovering or dragging.
- Use ten vertical equalizer sliders in Audio settings. Keep mute controls in the players and remember each player's mute state.
- Remove the second progress bar over the video when skipping or jumping to a percentage.
- Group right-click commands by media type and task. Change HDR processing directly from the video menu.
- Draw timeline previews in a separate overlay to prevent leftover frames and borders when moving the pointer.
- Show a tone-mapped opening picture sooner for supported local HDR videos on SDR displays, including when browsing forward and back.
- Add **Settings → Video → HDR processing**. Choose Automatic, Off or HDR passthrough for PQ and HLG videos. Automatic remains the default.
- Show how UltraPXL is displaying each HDR video when it opens. Press **I** for the source format, including Dolby Vision profiles when available.
- Fix tone mapping that remained active with processing Off on Dolby Vision videos with an HLG base layer. Use verified cached HDR information to avoid rendering the opening frame twice on Next and Previous.
- Preserve Dolby Vision Profile 5 colors when tone mapping is Off and prevent an incorrectly colored opening picture. Skip redundant redraws while the player reads video metadata.
- Keep fast opening previews for SDR and most HDR videos with processing Off. When a matching HDR preview is unavailable, wait for playback to avoid a flash of different brightness or color.

## 0.3.0-beta.1 — Pre-release

### Updates and interface

- Choose **Settings → About → Version and updates → Include beta and release candidate updates** to try preview builds. Stable updates remain the default. Turning previews off cancels pending preview installs and keeps the current version.
- Download a newer portable ZIP or all-users installer from About. **Just me** installations can verify and install eligible previews on exit.

- Show the file location and available audio and video bitrates in Information. Press **I** in the music player to see track details.
- Group image performance and RAW options under Performance, add practical examples to Help on each Settings page and link the developer’s GitHub profile from About.
- Open the GitHub bug report form from About or any Settings page.

### Camera RAW and image browsing
- Speed up full-resolution RAW processing on the CPU and give GPU setup a brief chance to finish on the first large photo.
- Add optional GPU RAW development for supported Bayer cameras. The beta uses Direct3D 11, releases temporary buffers after each photo and falls back to the CPU when needed.
- Add an optional 2 GiB disk cache for faster repeat opens of full-resolution camera RAWs. It is off by default.
- Clarify that the browsing mode in **Settings → Performance** controls RAW preloading and parallel decoding for HEIC, HEIF and AVIF. Existing settings carry over. Performance prepares up to four full-resolution RAWs ahead and keeps recent photos available for reversals. Parallel development adapts to sensor size and available memory.
- Stream more RGB PNGs on SSSE3-capable x64 processors while keeping the Windows decoder for very small or highly compressed files.
- Speed up alpha conversion in APNG, WebP and other RGBA images on x64 CPUs with AVX2.
- Reduce RAW preview delays when reversing direction, stream non-interlaced APNG frames one row at a time and speed up opaque RGB conversion for PNG and WebP.

### Video, music and animation
- Show track details sooner after opening music or switching songs, and reduce the work needed to draw animated GIFs.
- Reuse compiled video shaders across launches to reduce playback startup time on supported GPUs.
- Start loading video earlier and prepare silent first-frame previews of nearby local videos in both directions. Show a preview as soon as graphics setup finishes when available. Respond directly to player replies to avoid flashing a loading message between videos.

## 0.2.0

- Added separate photo, video, music and project icons for files and Explorer thumbnail badges. Music and video now have their own taskbar groups. The taskbar icon follows the media in each window.
- Added **Edit with UltraPXL** for a single file in Explorer and `--edit` for direct editing without opening a player. Explorer also offers actions to play or queue selected songs.
- Added window reuse settings for each media type, a separate-window override and automatic music pause and resume during video playback.
- Fixed occasional missed volume changes above 100% while audio or video playback filters were being rebuilt.
- Added a media-themed installer with **Just me** and **All users** choices, plus a portable ZIP with settings beside the program. Both editions include RAW decoding, playback and editing runtimes.
- Bundled the x64 Vulkan loader required by the playback and export engines, including when they use software decoding.
- Fixed startup on Windows systems missing `VCRUNTIME140.dll`. The viewer links the C runtime statically and full packages carry private dependencies for camera RAW.
- Per-user installations can check GitHub daily and apply a verified upgrade on exit. Shared and portable copies use manual checks.
- Added privacy and security policies, offline update signing, distribution tests and Windows release checks.

- Photo and video cropping now opens with an adjustable frame, eight handles, a thirds grid and a dimmed surround. Reopen a crop to expand or reposition it against the original.

- Redesigned Quick Edit around a larger preview with a tool rail, contextual controls, switches, color picker, crop guides and dedicated video and audio timelines. Save and Export remain available in the header.

- Fixed gray flashes in Quick Edit during slider adjustments, cropping and timeline drags. The preview and labels stay visible while controls update.

- Added Quick Edit for local photos, single videos and audio tracks. Save non-destructive `.upxl` projects, undo changes, compare previews and export an independent file with format-specific options. **Ctrl+Shift+E** opens the editor.
- Added optional local FFmpeg setup and generated-media checks for editing, export quality and original-file protection.

- Open **Ctrl+,** to configure photos, video and audio in one window. Choose startup behavior, video autoplay, audio preview timing and separate playback shortcuts. Reset individual sections without losing saved EQ presets.

- Scrub audio live by dragging the waveform. Hear each preview while playing, or stay paused and follow the timestamp, lyrics and spectrum silently.
- Search and reorder the audio queue, save UTF-8 playlists, name equalizer presets and customize audio shortcuts. Set exact speed and seek intervals, repeat a section with **B** and optionally resume long recordings.
- Reuse the audio engine across manual changes, limit boosted peaks, smooth crossfades and pause if a selected output disappears. Show cover art in Windows media controls, build waveforms progressively and calculate the spectrum on demand.
- Updated the welcome illustration with a play symbol in the sun and a waveform in the lake.
- Added a dedicated audio player with album artwork, waveform seeking, a queue, shuffle, repeat, mini player and Windows media controls. Audio playback uses the optional mpv runtime and continues when minimized.
- Added local M3U, M3U8 and CUE support, synchronized LRC lyrics, a ten-band equalizer, ReplayGain, output selection, gapless queueing, optional crossfade, a spectrum display and a sleep timer. Photo and movie folders exclude music by default.

- Add chapter selection, A–B repeat and a resizable, always-on-top picture-in-picture mode. The viewer returns to its previous size when opening a photo.
- Adjust subtitle size and appearance, correct audio and subtitle timing independently and switch between automatic and software decoding.
- Follow fast drags on high-frame-rate 4K clips using keyframe previews when exact seeks fall behind. Fall back to exact seeking when the available keyframes land too far away.
- Click elapsed time for milliseconds. Right-click either circular skip button to change its interval and the **J / L** shortcuts together.
- Hover over the speaker for a volume slider. Three speaker levels show normal volume. Amber marks temporary amplification up to 200% with peak limiting.
- Click playback speed for presets, a slider and direct numeric entry from 0.25× to 4×. Double-click to reset.

- Browse photos and local videos together. The [optional video runtime](CONTRIBUTING.md#video-setup) adds synchronized playback, seeking, sound, speed, looping, frame stepping and track selection. See [controls](docs/interface.md#video-playback) and [tested combinations](docs/verification.md#local-video-playback).
- Generate a frame preview for local videos when Windows supplies no thumbnail. Place the play badge in the corner so the preview stays visible. Inspect dimensions, frame rate, decoder and audio details with **I**.
- Fix striped previews for videos with rotation metadata, including portrait H.264 and H.265 (HEVC) recordings.
- Update the main video picture while dragging the timeline, including frames between keyframes. Fast drags skip outdated preview requests and keep the final position.
- Reuse the player between consecutive movies and the preview decoder across missing strip thumbnails. Include the player and preview processes in the optional RAM readout.
- Hover over the timeline for a silent preview. Zoom and pan the video, rotate it or adjust its aspect ratio. Copy a frame with **Ctrl+C** or save it as a PNG with **Ctrl+S**.
- Keep volume, mute and speed across sessions. Use **⋯** to enable resume, play the next video automatically or repeat the folder's videos.

## 0.1.26

- Open the author’s GitHub profile from the About dialog.
- Add viewer and About screenshots, portable upgrade instructions and a Windows release workflow that publishes a tested ZIP and SHA-256 checksum for matching version tags.

## 0.1.25

- Show the running version in the menu and the new **About UltraPXL** dialog. Check for published updates on demand and open GitHub releases in the default browser.

## 0.1.24

- Fix the flash of stock checkboxes, dotted focus outlines and mismatched backgrounds in Settings. Switching **Follow Windows theme** only repaints the full dialog when its colors change.

## 0.1.23

- Brighten the dark theme's neutral canvas, title bar and panels for better separation from dark desktop backgrounds.
- Match Settings dropdowns to the menu highlight and replace the bright scrollbar strip with a slim themed thumb. Keep Windows scrolling, keyboard input and high-contrast scrollbars.

## 0.1.22

- Darken the neutral canvas, panels and title bar in the dark theme. Keep the blue accents and light theme colors.
- Restore Windows font smoothing for menus and dialogs and the default Direct2D text mode for the viewer. Switches and chevrons retain their smooth edges.

## 0.1.21

- Restore the blue accent, color app icon, landscape illustration and warning colors. Darken the neutral canvas, title bar and panels in the dark theme. Keep the smoothed Settings controls and menu chevrons.

## 0.1.20

- Use neutral grayscale themes, a brighter dark canvas and grayscale text smoothing around photos. Keep the original image colors and the RGB histogram channels.
- Smooth Settings switches, buttons, focus borders and dropdowns across display scales. Replace the circles behind submenu arrows with single chevrons. Apply the same corner treatment to selected items in dropdowns and the F1 guide.

## 0.1.19

- Give the viewer, filmstrip, information panel, menus, Settings and F1 shortcut guide a shared light and dark design. Settings previews the selected theme and keeps validation errors in the dialog.
- Prepare the nearest local RAW file's embedded JPEG when memory permits. Preview pixels stay separate from the developed image. Full development still runs only for the selection.
- Allow the optional LibRaw runtime to use eight threads on systems with sufficient processor and memory headroom. This reduces some development times at the cost of higher peak memory.

## 0.1.18

- Fixed maximize and restore on the custom title bar. Dragging off the button before releasing cancels the click.
- Show each side arrow only while its own target is hovered or keyboard-focused. Moving across the middle of a photo keeps both arrows hidden.

## 0.1.17

- Moved browsing to auto-hiding side arrows, rotation and deletion to the title bar, and photo details, zoom and fullscreen to a slimmer footer. The optional filmstrip has a hover state and selection marker.
- Added an opt-in RAM readout in Settings and the Window and input menu. The endurance report now includes process GDI and USER object counts and system-wide paged and nonpaged pool usage.
- Replaced numbered thumbnail placeholders with loading dots and an unavailable-image icon. The visible strip uses reduced JPEG decoding and keeps file order under memory pressure.
- Double-clicking a photo now restores Fit and recenters the view. Added keyboard panning, mouse Back/Forward navigation and alternate keys for fullscreen, image information and clockwise rotation. Ctrl+wheel zooms and Shift+wheel browses on the canvas.
- Adopted the [MIT License](LICENSE) for UltraPXL and included it in portable archives and per-user installations.

## 0.1.16

- Added linked comparison, zoom persistence, pixel sampling, a histogram, expanded EXIF details, a responsive filmstrip, animation stepping and slideshow looping.
- Added multipage TIFF and ICO navigation, supported SDR AVIF sequences, Radiance HDR, OpenEXR and farbfeld. Added experimental [high precision inspection](docs/color-management.md#high-precision-inspection) on HDR displays.
- Released large Fit textures after settling and fixed dark lines at tile boundaries during strong reductions.
- Added local folder refresh, file identity checks and stricter recycling and preload rules. Added explicit alpha-preserving clipboard output, Open with and wallpaper commands.
- Grouped menu actions and added keyboard toolbar focus, Windows theme tracking, high contrast and native maximize-button hit testing.
- Added a [portable ZIP packager](CONTRIBUTING.md#package-a-portable-preview), a [per-user installer](CONTRIBUTING.md#per-user-installation-and-testing), optional Windows registration and [stress and performance checks](docs/verification.md#desktop-results-for-0116).

## 0.1.15

- Reduced memory use for eligible large grayscale and opaque color stills. Full-resolution samples stay available for inspection, thumbnails, copying and printing.
- Added separate benchmark columns for stored and expanded pixel bytes. See [memory and timing measurements](docs/verification.md#desktop-results-for-0115) and the [optional pixel comparison](CONTRIBUTING.md#optional-large-image-comparison).

## 0.1.14

- Extended full-resolution JPEG, PNG, TIFF and BMP viewing to 32,768 pixels per side and 1 GiB of decoded pixels when memory permits. The other format limits and preload budget remain in place.
- Accelerated SDR rendering for opaque 10-bit BT.2020 PQ and HLG AVIFs with explicit color tags. Avoided the full lookup table setup on small BT.709 PQ images.
- Corrected 16-bit still PNG rounding, including alpha, interlacing and rotated photos. The working image remains 8-bit BGRA.
- Removed a redundant full-frame write during RAW display conversion. Added [pixel comparisons](CONTRIBUTING.md#optional-camera-corpus) against stock LibRaw.
- Added per-visit benchmark results and an optional slowdown threshold. See [performance and limits](docs/verification.md#desktop-results-for-0114).

## 0.1.13

- Accelerated SDR display of opaque 10-bit BT.709 PQ AVIF images without an ICC profile. Native HDR output remains future work.
- Added an optional four-thread LibRaw build with a stock decoder fallback. See [setup](CONTRIBUTING.md#camera-raw-setup) and [measurements](docs/verification.md#desktop-results-for-0113) for the memory trade-off.
- Added **RAW camera previews** to Settings. Turn it off to show only the developed frame in the main view.

## 0.1.12

This preview combines milestones 0.1.9 through 0.1.12.

- Extended HEIF support to JPEG payloads and additional compressed or uncompressed RGB layouts. Open merged RGB and CMYK Photoshop images with transparency.
- Added an [optional camera decoder](CONTRIBUTING.md#camera-raw-setup) and marked embedded previews. Move on after a preview draws or wait for full detail.
- Added memory checks and visible GPU tiles for images over 384 MiB, with a 512 MiB ceiling and unchanged 16,384-pixel side limit.
- Added [SDR color management](docs/color-management.md) for supported embedded and monitor profiles, with profile status in the image information panel.

## 0.1.8

This preview combines the planned 0.1.7 static-format work and the 0.1.8 playback milestone with the photo viewer tools.

- Added built-in HEIC/HEIF, AVIF, JPEG XL, TGA, QOI and Netpbm support, plus limited SVG and merged PSD previews and optional Windows RAW decoding. See [format limits](docs/formats.md).
- Added automatic GIF, WebP and APNG playback, pause and replay. Animation decoding uses one pending frame and a separate canvas limit.
- Added a native settings dialog with 18 editable shortcuts, adjustable slideshow timing and sorting by name, date modified, size or type.
- Added a scrollable EXIF panel, clickable thumbnails, a transparency grid, always-on-top mode and native single-page printing.
- Protected queued arrow taps from timer resets on frequent redraws. A pending selection keeps the last composited animation frame visible.

## 0.1.6

- Added a [decoder selection layer](docs/architecture.md#decoding-engine) for full-resolution JPEG and PNG images. Eligible files use Rust libraries. Windows Imaging Component (WIC) covers other variants. WebP continues to use `image-webp`.
- Let supported decoders stop work when a newer selection takes priority. Kept the same size limits and full-detail inspection behavior.
- Added the decoder name to benchmark reports and an optional local pixel comparison against WIC. [Measurements](docs/verification.md#desktop-results-for-016) include the cases where memory or latency increased.

## 0.1.5

- Added synchronized DXGI presentation with a Direct2D window fallback. Changed large texture replacement to limit retained upload memory.
- Improved natural sorting and initial neighbor lookup in large folders. Added GPU readback checks for zoom, rotation and resize. [Results](docs/verification.md#desktop-results-for-015)

## 0.1.4

- Limited the second predicted photo to quick navigation and released extra frames when switching to detailed inspection.
- Delayed the keyboard loading indicator by up to 75 ms while keeping the previous image visible. A completed image can appear immediately.
- Improved EXIF rotation and separated decoding, uploads and presentation in performance reports. [Results](docs/verification.md#desktop-results-for-014)

## 0.1.3

- Added directional preloading and brief reuse of the previous photo, subject to the shared memory budget.
- Added three saved speeds for held keys and forward/reverse benchmark routes. [Results](docs/verification.md#desktop-results-for-013)

## 0.1.2

- Stopped zoom-out at Fit. Reduced temporary copies and reused decoder and graphics resources.
- Added opt-in, local CSV benchmarks for single images and folders. [Results](docs/verification.md#desktop-results-for-012)

## 0.1.1

- First tracked Windows viewer with a custom frame, folder navigation, Fit and actual pixels, pan, rotation, slideshow, fullscreen and Windows file actions.
- Reduced idle memory after browsing and gated repeated navigation on successful draws to avoid skipping images. [Regression check](docs/verification.md#011-memory-and-navigation-regression-check)
