# Interface and interaction

[Project home](../README.md) · [Product](product.md) · [Architecture](architecture.md) · [Verification](verification.md)

See [input defaults](#input-defaults) for shortcuts. For manual checks on real displays, include high contrast, keyboard access, Snap and changes of monitor DPI.

## Appearance and controls

The viewer, thumbnail strip, information panel, right-click menu, Settings and F1 guide use neutral gray surfaces. Blue accents, checkmarks and short bars identify active controls and selections. The logo, app icon and opening illustration retain their colors across themes. On the welcome screen, a play symbol in the sun and a waveform reflected in the lake hint at video and audio support. A dot accompanies the temporary camera preview label while RAW development runs. Playback errors use an exclamation mark.

Press **F1** to browse the shortcut reference. The selected row has the same highlight and accent bar as **Settings → Keyboard shortcuts**. The key combination stays on the right. In Settings and Quick Edit, an outline and underline show which text field has focus. Windows handles text selection, keyboard navigation and scrolling.

## Opening files and reusing windows

By default, opening a file from Explorer or the command line gives each photo a new window. Videos share a video player and audio files share a music player. Opening the current song or video again brings it back without restarting it. A playlist replaces the queue. Project files open in a separate editing session.

- In **Settings → Window behavior**, choose a new window, reuse the same media type, or reuse the most recently active viewer for each media type. The last option can switch a window between photos, music and video. A window with a modal dialog such as Quick Edit is unavailable for reuse. Installed and portable copies stay independent.
- Hold **Shift** while opening a file for a new window. Inside UltraPXL use **Ctrl+Shift+O** with the default shortcuts. Ordinary **Open**, drag and drop, and folder navigation keep targeting their current window.
- A reused player keeps its window mode and playback settings. Minimized players restore. You can turn off bringing reused windows to the front.
- Starting a video pauses music in a separate player. It stays paused across video changes. Only music automatically paused by UltraPXL can resume when the last video ends or closes. You can disable either behavior.
- During setup, select the audio file types you use. In Explorer choose **Play with UltraPXL** for a selection of songs or **Add to UltraPXL queue** to append them. On Windows 11 look under **Show more options**. Adding to an empty player starts playback. The audio actions apply to individual tracks, not playlist files.

The blue landscape represents photos, the violet play button represents video, the teal musical notes represent audio and playlists, and the orange pencil represents Quick Edit projects. When UltraPXL is the default app for a registered type, Explorer uses that icon both for files without a thumbnail and for the small badge on available thumbnails. The badge depends on Explorer’s **Display file icon on thumbnails** setting.

Music and video get their own taskbar groups so you can switch directly between them and your photos. When you switch media in one window, its icon and taskbar group follow the selection. The welcome screen and photos use the main UltraPXL icon. An existing pinned shortcut can keep its original icon alongside the running player.

From a terminal, use `UltraPXL.exe --new-window "movie.mp4"`, `UltraPXL.exe --play "one.mp3" "two.flac"`, or `UltraPXL.exe --enqueue "next.wav"`. Explorer can send one Play request per selected item. UltraPXL groups Play requests arriving less than a second apart. Use one command with multiple paths for explicit ordering.

## Settings

Press **Ctrl+,** from the welcome screen or viewer. During playback the dialog opens to **Video** or **Audio**. Select **? Help** or press **F1** in Settings for practical examples and advice on the current section. Help and **About → View licenses** use the theme you’re previewing. Scroll with the wheel or Page Down, select text and press **Ctrl+C** to copy it. Press **Esc** to return to Settings with your edits intact.

**Save** applies all sections together. In Settings, **Cancel**, Escape and the close button discard the draft, including theme previews and resets. Invalid values take you back to the field that needs attention. Window behavior applies on Save. UltraPXL writes most other preferences on normal exit.

| Section | What you can change |
| --- | --- |
| General | Follow Windows or choose a theme, stay on top, display RAM usage, restore the last window or open centered or maximized. Include audio in mixed folders on the next open. Choose manual project saving or automatic saving beside the source or in the local library. |
| Photos | Set sorting, held-key speed, wheel behavior, zoom, transparency, thumbnails and slideshows. Sorting preserves the active playback queue until you reopen the folder. |
| Performance | Choose how far to prepare RAW images ahead and how many threads HEIC, HEIF and AVIF can use. Control camera previews, the RAW disk cache and GPU RAW separately. |
| Video | Set speed, seek step, volume, automatic or software decoding, HDR processing, milliseconds, subtitle size and style. **Play on open** controls manual browsing. Choose separately whether to stop at the end, play the next video or repeat the folder. |
| Audio | Set speed, seek step, volume, track transitions, repeat, ReplayGain, spectrum and scrubbing. Drag the ten equalizer sliders or use the arrow keys for 1 dB steps. Choose **Flat** to return all bands to 0 dB. You can also select presets saved in the player. |
| Window behavior | Choose which windows to reuse, whether to bring them forward and when video pauses or resumes music. |
| Keyboard shortcuts | Choose **Photos and viewer**, **Video** or **Audio**. Select an action, click **Shortcut** and press the key combination. Press **Esc** to cancel recording or use **Clear** to remove the binding. **Reset shortcuts** affects only the selected group. Press **F1** in the viewer for the saved shortcuts. |
| File associations | Inspect recognized extensions and open Windows Default apps. Windows manages the actual associations. |
| About | See the version, check for the optional playback engine, view licenses, visit the developer’s GitHub profile or open the update dialog. |

Audio and video remember their mute states separately. Use the speaker button in each player to mute or unmute. Saved volume tops out at 100%. Higher gain is temporary. The center mark on the player volume slider is 100%. The portion above it uses a separate color in light and dark themes. The center tick on each equalizer band marks 0 dB. Turning off resume and saving clears positions for that media type.

To restore defaults, use **Reset section** beside **Help** at the top of the current section. Audio keeps your named EQ presets. In **Keyboard shortcuts**, **Reset shortcuts** restores only the selected group. Choose **Save** to apply the changes or **Cancel** to discard them.

## Quick Edit

In Explorer, right-click a single photo, camera RAW file, video or audio track and choose **Edit with UltraPXL**. On Windows 11, look under **Show more options**. The installer adds this action for the file types you select. You can keep another app as the default. Quick Edit opens on its own, leaves other players alone and exits when you close it. The portable equivalent is `UltraPXL.exe --edit "My clip.mp4"`.

Choose the pencil in the title bar, **⋯ → Quick Edit** or **Ctrl+Shift+E** on a local file. Playback pauses while the editor is open. A new editing session starts from the current photo orientation, movie time or audio track. A marked A–B range or CUE excerpt initializes the trim. Existing edits for the same source take precedence.

Pick a tool on the left and adjust its settings on the right. Drag sliders for a live preview or type precise values beside them. The actions below the preview change with the media. A blue dot beside the filename marks unsaved edits. **Undo**, **Redo**, **Reset**, **Save edits** and **Export** stay at the top.

Choose **Output** to select a format and quality. **Advanced** shows options for the selected format, and **Presets** stores combinations for reuse. From an editing tool, **Export** opens Output first. From Output or Advanced it opens the review. Press **Esc** to cancel an export in progress.

| Action | How it works |
| --- | --- |
| Save edits · **Ctrl+S** | Write a versioned JSON `.upxl` project. By default `Mountain.jpg` gets a neighboring `Mountain.jpg.upxl`. No duplicate image or movie is stored. |
| Save as · **Ctrl+Shift+S** | Keep a separate version of the project. Open that file explicitly to return to the version. |
| Export · **Ctrl+Shift+E** inside Quick Edit | Select the format and options, then click **Export** to review conversion details. Choose an unused filename. A completed copy plays or opens without the project or original. |
| Undo and redo | Use **Ctrl+Z**, **Ctrl+Y** or **Ctrl+Shift+Z**. Reset restores the source appearance. The current session retains up to 50 undo steps. |
| Compare | Hold **Space** outside fields, dropdowns and switches or click **Original** on a photo or video. Click again to return to the edited preview. |
| Presets | Save the current export options under a name. Settings are also remembered per format after successful export. **Recommended** resets the selected format. |

**Project storage.** Manual saving is the default. In **Settings → General → Quick Edit projects**, choose automatic saving on close beside the original or in the local library under `%LOCALAPPDATA%\UltraPXL\Edits`. Opening an original for normal viewing always shows the original. Enter Quick Edit to restore matching edits, or open a project through the file dialog, drag and drop or command line. A project references its source by filename when the files are together. Keep both files together when moving them. If the source moves separately, locate a matching copy when prompted. File identification checks size and sampled content. A project is not a backup. Projects can include paths, tags, labels and the positions of obscured content. Share the finished export when that information is private. Reselect replacement artwork after loading a project.

### Crop photos and videos

Choose **Crop** to see the full picture with a grid around the current selection. Drag an edge or corner to resize the frame. Drag inside a smaller frame to reposition it. **Crop ratio** centers a new frame and keeps that proportion as you resize. Choose **Free** to unlock it. **Exact crop** shows the selection in original source pixels before rotation or flips. Press **Esc** during a drag to cancel that movement.

**Apply crop** or **Enter** shows the result. **Edit crop** returns to the full image and lets you expand the same selection again. **Clear crop** restores the full frame. Changing tools, saving a project or exporting uses the current selection even if the grid is visible. Straightening, resizing and markup appear in the result preview.

With **Lock proportions** on, type a width or a height. The other field shows **0** for automatic sizing. **Resize (%)** uses the cropped dimensions after rotation, updates the width and turns the lock back on. Enter **100** to restore the cropped size. To specify both dimensions independently, turn off **Lock proportions**.

### Photos

Adjust exposure, brightness, contrast, saturation, temperature, highlights, shadows, sharpness and denoise. Crop precedes rotation, flips and straightening. Zero width or height derives that dimension automatically. Set the percentage for proportional resizing. Where available, page and animation frame indexes start at zero. Only one rendered page or frame is exported.

**Markup** supports pen strokes, arrows, rectangles, text labels, blur and pixelation. Choose a tool and drag across the picture. Click the color swatch or enter a six-digit hex color. Enter text before placing a label. Check marks again after changing geometry. Use **Test compression** for a temporary full export, actual encoded file size and a scaled preview. See [photo encoders and precision limits](formats.md#quick-edit-photo-formats).

### Video and audio

Drag the timeline handles or enter start and end in seconds. An end of 0 means through the end. Choose **Keep range** to trim or **Remove range** to cut out the middle. Click the timeline to position the playhead. In video, comma and period step by the nominal frame interval outside text fields. Accuracy varies with frame timing and indexes.
**Play preview** renders up to six seconds from the playhead. It uses the optional mpv runtime and can produce sound. The playhead follows the source time at the selected speed and jumps over removed sections. **Stop preview** leaves it at the current position. Press Play again to continue. At the end of the retained material, Play starts over from the first retained section.

- Movies support crop, rotation, flips, resize, brightness, contrast, saturation, speed, gain, mute, normalization and fades. Choose MP4, MKV, MOV, WebM, animated WebP, GIF or a PNG frame from the selection start. Choosing an audio format extracts sound.
- Audio supports trims, speed, gain, normalization, fades, tags and JPEG or PNG covers. Choose FLAC, WAV, MP3, M4A, AAC, Opus, Ogg or AIFF. Tag and cover support vary by container.
- **Automatic** can copy compatible streams without encoding. **Stream copy** cuts at packet or keyframe boundaries and may include adjacent material. **Lossless** rejects incompatible conversions. Lossless encoding preserves the rendered result at the selected precision. It cannot undo earlier compression. Inspect the review before exporting.
- For recognized BT.2020 HLG and PQ clips, **Export → HDR output** defaults to **Preserve HDR**. When edits require encoding, Automatic uses 10-bit HEVC for MP4, MOV and MKV, and VP9 or AV1 for WebM. For lossless encoding, choose MKV with FFV1. Quick Edit shows a tone-mapped SDR preview even when exporting HDR. The viewer's HDR setting does not affect exports.
- Choose **Convert to SDR** for an SDR movie, GIF, animated WebP or PNG frame. This choice stays in a saved project or named preset. It does not carry over from the last export to a new clip.
- Re-encoding a compatible Dolby Vision clip uses its HLG or PQ base picture. Edits discard Dolby Vision and other dynamic HDR metadata. To keep Dolby Vision signaling, use **Stream copy** with MP4 or MKV. MOV can lose that signaling. Clips with unclear HDR tags or an unsupported base layer require stream copy.
- The **Advanced** panel adapts to each format. A zero rate, bitrate or keyframe interval uses the encoder default. Target file sizes are estimates. **NVIDIA NVENC** is optional. If the hardware encoder cannot start with the requested settings, Quick Edit selects software encoding and shows this in the review.

Editing needs a regular file on a local fixed drive. See [runtime setup](../CONTRIBUTING.md#quick-edit-setup) and [verification](verification.md#quick-edit-audio-and-video-exports) for supported combinations and test limits.

## Windowed layout

```text
+------------------------------------------------------------------------------------+
| UltraPXL   Coast_012.jpg                       Rotate L/R   Delete   Open   …  _ □ × |
+------------------------------------------------------------------------------------+
|                                                                                    |
|     ‹                            Centered photo                              ›     |
|                                                                                    |
+------------------------------------------------------------------------------------+
|                         Optional thumbnail strip                                   |
+------------------------------------------------------------------------------------+
| Strip  Info  Slides | 12 / 158 | 4096 × 2160 · JPG | 3.2 MB     RAM   − Fit +  Full |
+------------------------------------------------------------------------------------+
```

The title bar uses 40 device-independent pixels (DIPs) and the footer uses 42. A visible filmstrip reserves another 64. Fit uses the remaining area so the bars never cover the bottom of the photo. Fullscreen keeps the full viewport and hides the controls after inactivity.

- **Title bar** — Drag empty space to move the window. Long filenames retain their extensions. Narrow windows move rotation and deletion to the menu and hide the app name to leave room for the filename.
- **Canvas** — Hover halfway up either edge of the photo area to reveal that side’s arrow. It disappears when the pointer leaves. Tab also reveals the focused arrow. Arrows appear only for available directions and follow the photo area when the information panel or thumbnails open.
- **Filmstrip** — The first footer button toggles three to nine slots according to available width. The selected photo has an accent outline and a short mark below it. Thumbnails preserve the source aspect ratio. Click a preview or scroll over the strip to navigate.
- **Footer** — The left group controls the filmstrip, information and slideshow. The right group controls zoom and fullscreen. The position, oriented dimensions, format and file size appear as space permits. Click the zoom label to switch between Fit and actual pixels. Small windows keep the full command set in the menu and keyboard shortcuts.
- **Memory** — Open Settings with **Ctrl+,**, check **Show RAM usage** and select **Save**. Alternatively, right-click and choose **View and browsing → Show RAM usage**. The footer shows the combined private working set of UltraPXL and its active video and preview processes, rounded up to MiB. Dedicated GPU memory is separate. A **WS** fallback sums total working sets and can count shared pages more than once. An unavailable reading shows a dash. The label hides when space is tight or a video control hint takes priority. Sampling runs every two seconds while enabled in a window and pauses when minimized or fullscreen.

### Custom frame contract

Click the square between Minimize and Close to maximize or restore. Releasing outside the square cancels the click. Fullscreen uses its own footer button or F11. Preserve drag, edge and corner resize, double-click title bar to maximize or restore, system menu, Alt+Space, Alt+F4, task switching, and keyboard snapping. Distinguish caption, buttons, client area, and resize hit targets. Verify maximize respects the taskbar and Snap Layouts work on supported Windows 11 configurations. Use system-provided corners and shadows where available.

Scale controls and hit areas per monitor. At 100% zoom, one source pixel maps to one physical display pixel even when Windows scales controls to 150%. Recompute the layout when switching monitors. Keep the point under inspection visible.

### About and updates

Right-click or open **More options (⋯) → Help → About UltraPXL**. The menu and dialog show the running version. You can also open **Settings → About → Version and updates**. By default, **Check for updates** compares your version with the latest stable GitHub release.

Turn on **Include beta and release candidate updates** to try upcoming features. Test builds may have bugs. The same choice applies to manual and automatic checks. A stable release takes priority over its own previews. Turning the option off cancels pending preview installations and keeps your current build until a newer stable version is available. To try the first beta from 0.2.0, download it from [GitHub releases](https://github.com/Avaxerrr/UltraPXL/releases) yourself.

Choose **Report a bug** in the Settings sidebar or **Report a bug on GitHub** in About to open the [bug report template](https://github.com/Avaxerrr/UltraPXL/issues/new?template=bug_report.md) in your browser. Include the version and steps to reproduce the problem. UltraPXL sends no files or logs. Review any screenshots for personal details before submitting a public issue. [Report security vulnerabilities privately](../SECURITY.md).

**GitHub releases** opens the project’s releases page. **GitHub @Avaxerrr ↗** opens the author’s GitHub profile. Use **Tab** to focus a button and **Space** to activate it. Close the dialog with **Esc** or the close button at any time, including while a check is running.

**Just me.** Automatic updates start enabled. After eight seconds, the viewer checks GitHub in the background if the previous automatic check was at least a day ago. A newer installer is downloaded and verified before it can run. Close all UltraPXL windows to finish the upgrade. Setup waits for the app to exit and never forces a close. Keep the app open during a download. You can retry an interrupted download from About.

Select **Automatic updates on exit** to switch to manual checks and discard the queued update. Select **Check for updates** and then **Download update** if available. Updates send no photos, filenames or settings. The preview uses a [separate update signature](../SECURITY.md). An unavailable or unverified package leaves the current installation in place.

![Manual update check in the earlier About dialog](screenshots/about.png)

**All users.** Setup installs to Program Files with administrator approval. Start menu and desktop shortcuts are shared. Each person chooses default apps in Windows Settings. Check for updates in About, choose **Get installer** and ask an administrator to run the newer installer. Close UltraPXL in all sessions first.

**Portable or built from source.** Check for updates manually. For a portable upgrade, choose **Download ZIP** when an update is available, close UltraPXL, extract the new ZIP into a fresh writable folder and copy the old `Data` directory into it. Keep the `UltraPXL.portable` marker beside the executable.

### Appearance

Turning on **Follow Windows theme** previews the current Windows app theme. Turning it off keeps the current colors. Choosing **Dark theme** manually turns off automatic switching. Settings repaints the controls together when the colors change.

The frame supports light, dark and system themes. The side arrows use a translucent backing that becomes opaque on hover or in high contrast. High contrast uses Windows system colors. Photos, thumbnails, pixel samples and RGB histogram traces retain their colors. The gray canvas shows through transparent pixels unless you enable the transparency grid.

Menus use the Windows menu font and its smoothing preference. Settings and F1 use the dialog font, and the viewer uses the default Direct2D text rendering mode. Text smoothing is independent of image scaling and control shapes.

Settings uses antialiased corners and round switch knobs. In Keyboard shortcuts, the F1 guide, Settings help and licenses, the scrollbar blends into the panel. Hover to reveal the arrows and a wider thumb. Dragging highlights the thumb in the accent color. The full Windows scrollbar area responds to the mouse. Windows draws the standard scrollbar in high contrast and in dropdowns, including Quick Edit.

Dropdowns use the menu selection marker and a chevron that points up when open. A single right chevron marks each submenu. The window manager handles the outer corners where supported. File and print dialogs follow Windows.

| Role | Dark | Light |
| --- | --- | --- |
| Canvas | `#2E2E2E` | `#E2E2E2` |
| Title bar | `#242424` | `#F6F6F6` |
| Control surface | `#2A2A2A` | `#FFFFFF` |
| Primary text | `#F6F6F6` | `#202020` |
| Secondary text | `#C6C6C6` | `#555555` |
| Focus and active state | `#82CBFF` | `#076BB7` |

Show a keyboard focus outline and distinguish errors with text and icons. Respect reduced motion. Optional hover effects must never block the command. Defer blur, glass, custom colors, and other effects until measured on integrated graphics.

## Input defaults

| Input | Command |
| --- | --- |
| Ctrl+O or drop a file | Open media. Drop several audio tracks to build a queue. |
| Left / Right or mouse Back / Forward | Previous / next file. When the image overflows the canvas, arrows pan unless Keep Zoom or comparison is active. |
| Page Up / Page Down | Previous / next file at any zoom |
| Home / End | First / last file |
| Wheel over the photo | Zoom at pointer by default. **Wheel changes images** changes the unmodified wheel to navigation. Ctrl+wheel always zooms and Shift+wheel always browses. |
| Drag or use the arrow keys | Pan a photo larger than the canvas. Ctrl+arrows also pan during comparison or with Keep Zoom enabled. |
| Plus / Minus | Zoom in / out around the canvas center |
| Double-click the photo or Ctrl+0 | Fit and recenter without changing rotation or fullscreen. Double-click an empty canvas to open a file. |
| Ctrl+1 | Actual pixels |
| Ctrl+R or Ctrl+. / Ctrl+Shift+R | Rotate clockwise / counterclockwise in the viewer |
| F11, F or Enter | Toggle fullscreen. Enter activates a focused button first. |
| F5 or Space | Start or stop slideshow. The timer defaults to 3.5 seconds and waits while an image loads. Set it between 250 and 600,000 ms. Starting from the last file returns to the first. Optional looping stops after a full run of failed selections. |
| Ctrl+, | Open Settings. Edit viewer and playback preferences or shortcuts. Save to apply. |
| A / . | Pause, resume or replay / advance one frame and remain paused |
| C | Pin the displayed snapshot on the left, then browse on the right. Press again to unpin. |
| P / H | Toggle the pixel readout on either pane / toggle the current RGB and luma histogram |
| Ctrl+Page Up / Down | Previous / next page or embedded icon |
| Tab / Shift+Tab | Focus the next / previous enabled control. Enter or Space activates it. Escape clears focus. |
| I or Ctrl+I | Toggle the information panel. Scroll with the wheel over the panel and click × to close. |
| T | Toggle the responsive thumbnail strip. Click a tile or use the wheel over the strip. Dots mark pending thumbnails. An image icon marks an unavailable preview. Each slot keeps its file and remains clickable. The strip and information panel appear in windowed mode. |
| B / Ctrl+T | Toggle the checkerboard behind transparent pixels / toggle always on top |
| Ctrl+P | Open the native print dialog for the current frame |
| Ctrl+E / F2 | Show in folder / reload |
| Ctrl+C / Ctrl+Shift+C | Copy oriented image / copy full path |
| Alt+Enter | File properties |
| Delete | Confirm a request to recycle a local file. See [file handling](#files-and-settings). |
| Escape | Stop slideshow, then leave fullscreen on the next press if needed |
| F1 | Show shortcut help |
| Right-click, Menu key or Shift+F10 | Open the menu for Reload file, Show in folder, theme and input preferences |

See [key mappings](../crates/ultrapxl-desktop/src/commands/shortcuts.rs) and [action handlers](../crates/ultrapxl-desktop/src/window/actions.rs). Focused buttons have an outline and an accessible name. The frame uses Windows high-contrast colors when enabled. Check keyboard, Narrator and Snap behavior on the intended Windows configuration.

The [settings dialog](../crates/ultrapxl-desktop/src/settings.rs) supports 23 viewer actions, 18 video actions and 20 audio actions with Ctrl and Shift modifiers. Conflicts within a group are rejected. Audio can reuse viewer keys. Existing viewer overrides take priority over default video keys. Alternative keys for fullscreen, image information and clockwise rotation follow the default bindings. Custom assignments take priority. The arrows, Page Up and Page Down, Home and End, + and −, Space, Escape, Delete, Alt+Enter, F1 and menu keys remain fixed.

### Audio playback

Use a full package or [prepare a source build](../CONTRIBUTING.md#video-setup), then open or drop a [local track or playlist](formats.md#local-audio). A single song starts a naturally sorted queue of music in its folder. Drop multiple songs together or supply multiple song paths on the command line for an explicit queue. Minimize to keep listening. Windows media controls show the current title, artist and available cover art. Customize the bindings below under **Settings → Keyboard shortcuts** by selecting an audio action.

| Task | Controls |
| --- | --- |
| Play, pause or replay | **Space**, **K** or the center button. **Home** or **0** seeks to the beginning. |
| Previous or next | **P / N**, **Page Up / Page Down**, **Ctrl+Left / Right**, mouse side buttons or media keys. Manual steps wrap. Automatic playback stops at the end unless repeat is on. |
| Seek | Click the waveform or drag to scrub. During playback you hear previews by default. In **Settings → Audio**, choose 50, 90 (default) or 160 ms between previews, turn off **Audible previews**, or choose **On release** to defer seeking. Paused tracks stay silent. The time, lyrics and available spectrum follow the pointer. Release to settle on the selected time. Use **Left / Right** or wheel over the timeline. In **⋯ → Playback → Seek interval**, pick a step or enter 1–999 seconds. Seeking works before the waveform is ready. |
| Volume | **M** mutes. Use **Up / Down**, the mouse wheel or the volume slider. The center mark is 100%. Above 100%, the player adds linear digital gain up to 2×. A peak limiter reduces overload, which can change dynamics on loud recordings. A new profile starts audio at 60%. Saved levels are capped at 100%. Movie sound preferences are independent. |
| Rate | Click the speed or choose **⋯ → Playback → Playback speed** for 0.25× through 4×. **[ / ]** adjust by 0.05×. Press **Ctrl+R** to enter a value such as 1.37×. |
| Queue | **Q** opens the queue. Click a track to play it, Shift+click to play it next, drag it onto another row or use the arrows to reorder, or remove another entry with ×. Hold a dragged item over an edge row to scroll. Wheel to scroll. **⋯ → Manage queue** adds one song, inserts it next or keeps only the current item. Edits stay in the session until saved. |
| Find and save | **Ctrl+F** searches filenames, playlist labels and titles or artists learned during playback. Press **Enter** to play the first result or **Esc** to clear the search. **Ctrl+S** saves the full playback order, including duplicates, to an M3U8 or M3U file. Only local audio on fixed drives is included. |
| Repeat a section | Press **B** at the start, **B** at the end and **B** again to turn off A–B repeat. Leave at least 0.1 seconds between the points. Seeking outside a completed loop clears it. |
| Resume | Enable **⋯ → Playback → Remember listening positions** for recordings of at least ten minutes, M4B files and tracks tagged as podcasts, audiobooks or spoken word. UltraPXL saves up to 64 local positions without filenames in `listening.ini`. The first and last three seconds and CUE excerpts are excluded. Turning the option off clears audio history. |
| Shuffle and repeat | **S** shuffles the queue with the current track first. Previous retraces that order. **R** cycles off, repeat one and repeat queue. |
| Lyrics | **L** shows embedded lyric text or a matching local file such as `Song.lrc`. Timed lines highlight as they play. Click a timed line to seek. Scrolling pauses automatic following until you click a timed line or reopen the panel. |
| Equalizer | **E** opens ten bands from 31 Hz to 16 kHz. Click, drag or wheel a band within ±12 dB. Use **Presets → Save current bands as** for up to four named settings. You can recall, replace or delete each one. Boosted presets reduce the input level to leave headroom. |
| Output and transitions | Use **⋯ → Audio output** to select a device for this session. If Windows reports that the selected device disappeared, playback pauses and output returns to automatic. Check the destination before resuming. **ReplayGain** uses track or album tags when present. **Track transitions** defaults to gapless queueing. Choose 2–12 seconds for overlapping fades. The overlap is shortened for short tracks. |
| Display | **V** toggles a spectrum computed from the source before effects. Allow room below the track details. **F8** toggles a floating mini player. **F11** toggles fullscreen. **Esc** restores the window or dismisses a panel. |
| Keyboard navigation | **Tab** and **Shift+Tab** move forward and backward through the player and any open panel, including its close button. Press **Enter** to use the focused control. The play hint shows **Space** and your assigned shortcut. |
| Sleep | **⋯ → Playback → Sleep timer** pauses playback after 5–120 minutes. Choose **Off** to cancel. |

Photo and video browsing skips music by default. To include songs in later folder opens, use **⋯ → Manage queue → Browse all media types on next open**. Manual previous and next can then switch between songs, images and movies. Automatic music transitions still seek the next song. The current queue stays intact when you change the setting.

For eligible local files the player looks for embedded artwork, then cover.jpg, folder.jpg, cover.png or folder.png. A record illustration appears if none is available. Waveforms build progressively for recordings up to 24 hours. Spectrum analysis runs only when enabled and samples less frequently for tracks longer than two hours. Low memory, remote files or slow decoding can leave just the seek bar. Playback continues independently.

## Video playback

The full packages include the video runtime. For a source build, see [video setup](../CONTRIBUTING.md#video-setup). Open a movie from the file picker, drop it on the window or pass its path on the command line. Left and Right still change files. Video starts at 80% volume with sound on in a new profile. Existing profiles retain their saved volume and mute state. A normal close saves the time display, skip interval, mute state, volume up to 100% and playback speed for next time. Minimizing pauses playback and restoring resumes it if it was playing.

The video player can reuse compiled graphics shaders on later launches. It stores these files under `%LOCALAPPDATA%\UltraPXL\VideoShaders` or `Data\VideoShaders` in portable mode. To clear the cache, close UltraPXL and delete just that folder. The player can rebuild it when needed.

While playback starts, UltraPXL can show a scaled first frame as soon as the window opens. It prepares nearby local videos in both directions when memory allows, including from a photo in a mixed folder. The picture switches to normal video output as soon as the player is ready. Resuming a saved position skips the opening picture. With **HDR processing → Off**, most HDR videos can use this preview. In Off mode, Dolby Vision Profile 5 waits for the player to decode its colors. On SDR screens, Automatic and the SDR fallback for HDR passthrough can show a tone-mapped preview of local HDR clips up to 1080p. It may look softer for an instant. On HDR screens, or when resources are limited, these modes wait for the player. If no picture is available, a longer wait shows **Opening video…**.

The upper-left message explains how the player is displaying the HDR video. **Tone mapping off** means you are viewing the unadjusted levels. **Adjusted for your display** means Automatic is active, including when passthrough falls back on an SDR screen. **Passthrough requested** means the player has asked Windows for HDR output.

The message appears for 1.5 seconds on the first playback frame, including after Next and Previous. Seeking and looping leave it hidden. Press **I** to check **HDR source** for PQ, HLG or the Dolby Vision profile reported by the video track.

Right-click the video or open its **⋯** menu and choose **HDR processing**. The checked option applies to this video and future videos. The same setting appears under **Settings → Video → HDR processing**. See [PQ and HLG playback](color-management.md#hdr-video-playback).

- **Automatic** fits the video to your display. Start here for normal viewing.
- **Off** shows the encoded HDR levels as SDR. Use it to inspect the image without tone mapping. Colors may look washed out.
- **HDR passthrough** requests HDR output when Windows HDR is active on the current display. On an SDR display it uses Automatic.

| Action | Video controls |
| --- | --- |
| Play, pause or replay | Click the picture or blue button, **Space** or **K**. Playback normally stops on the last frame. |
| Time | Click elapsed time or choose **⋯ → Playback → Show milliseconds** to switch between seconds and milliseconds. Dragging and single-frame stepping show extra precision automatically. The time reflects the latest reported playback position or the current seek target. |
| Seek | Hover over the timeline for a time and frame preview without interrupting playback. Click to jump. Drag to pause audio and see the main picture follow the pointer in either direction. A slow decoder can show an approximate frame on large jumps and refine it when you hold still or release. Playback resumes only if it was playing before the drag. |
| Inspect | Use **Ctrl+wheel** over the picture or **+ / −** to zoom. Drag to pan, **Ctrl+0** to fit and center, **Ctrl+1** for actual pixels. |
| Rotate or stretch | **Ctrl+R** rotates right and **Ctrl+Shift+R** rotates left. Choose **⋯ → Picture → Aspect ratio** for Original, 16:9, 4:3, 1:1 or 2.39:1. These display adjustments reset on file change. |
| Capture a frame | **Ctrl+C** copies the frame and **Ctrl+S** opens a PNG save dialog. Pause and step to pick an exact frame. Capture preserves rotation and aspect adjustments and excludes subtitles, controls, zoom and pan. |
| Skip | The circular arrows and **J / L** use the same interval, initially ten seconds. Right-click either arrow or choose **⋯ → Playback → Skip interval** to pick a preset or type 1–999 whole seconds and press Enter. **Ctrl+Left / Right** still move by five seconds. **0–9** jump to 0–90% when duration is known. |
| Volume and mute | Click the speaker or press **M** to mute. Hover over the speaker to reveal the slider. Use **Up / Down** or the wheel for 5% steps. Double-click the slider or click its percentage to reset to 100%. Above 100%, amber indicates extra gain up to 200% with peak limiting. Amplification resets to 100% on restart. The Windows system volume stays unchanged. |
| Speed and repeat | Click the speed label or choose **⋯ → Playback → Playback speed → Adjust speed**. Pick a preset, drag the slider, or type a speed from 0.25× to 4× with up to two decimal places and press Enter. Wheel over the label or use the panel arrows for 0.05× steps. Double-click the label to restore 1×. **[ / ]** change speed by 0.25×. **R** repeats this video. |
| Step while paused | **, / .** step backward or forward and leave playback paused. Reverse stepping may require decoding from an earlier keyframe. |
| Audio and subtitles | **D** cycles audio and **S** or **CC** cycles subtitles. Use **⋯ → Audio** or **⋯ → Subtitles** for track selection, Off and timing adjustments. The Subtitles menu also loads external files. A matching sidecar such as `clip.srt` can load beside `clip.mp4`. Drop a subtitle file onto a playing video to select it. |
| Subtitle appearance | In **⋯ → Subtitles**, choose **Text size** (50–200%) or **Text appearance** for original styling, outlined white or yellow text, or white text on a dark box. These settings persist. Image-based subtitles and some authored styles can ignore text changes. |
| Timing | **Z / X** move subtitles earlier or later. **F3 / F4** move audio earlier or later. Each press changes 50 ms. The respective **Timing** submenu offers larger steps and reset. Offsets are limited to ±30 seconds and clear when leaving the file. |
| Chapters | **F6 / F7** select the previous or next chapter. **⋯ → Playback → Chapters** lists the available chapters with start times, up to 2,048 entries. Small divisions on the timeline indicate chapter boundaries. |
| A–B repeat | Press **Q** at the start, again at the end and once more to clear. The selected interval appears in amber. The end must be at least 0.1 seconds after the start. Seeking outside a complete interval cancels it. Use **⋯ → Playback → A–B repeat** to clear a single marker. |
| Picture in picture | Press **F8** to float the current viewer above other windows. Drag its top edge area to move it and resize from the borders. **F8** or **Esc** restores the window. Browsing to a photo restores it automatically. |
| Decoder | Press **F9** to switch between automatic hardware decoding with fallback and software only, or use **⋯ → Picture → Video decoder**. The preference persists. Press **I** in a normal window to check the active decoder. |
| Fullscreen | Double-click the picture or press **F11**, **F** or **Enter**. The footer hides after inactivity. Move the mouse or press **Tab** to restore controls. |
| Details and thumbnails | **I** and **T** in windowed mode. A corner play badge identifies video previews. If Windows has no thumbnail, the player can generate one for eligible local files. Dots indicate a pending preview. A centered play badge means no preview is available. |

The footer **⋯** opens playback options, also available under **Video** on the context menu.

- **After playback** defaults to **Stop**. Choose **Play next video** to continue through the videos in folder order or **Repeat videos in folder** to wrap at the end. Playback stops on an unreadable video. Manual browsing and slideshows still include photos. **R** takes priority and repeats only the current video.
- **Remember playback positions** is off by default. Enable it to resume up to 64 identifiable, unfinished videos. Positions start at three seconds and omit the last three seconds. Press **0** to restart. A normal close saves file identifiers and timestamps without filenames in `%LOCALAPPDATA%\UltraPXL\positions.ini`. Turning the option off clears these positions.

Custom key assignments take priority over optional letter shortcuts. When the timeline or speaker has keyboard focus, Left and Right adjust it. Press Escape to close a playback panel. The wheel over the speaker or speed label adjusts that control even when wheel browsing is enabled. Press Escape to leave control focus. The slideshow waits for a movie to end. Playback commands stop the slideshow. Video supports Copy file path, Show in folder, Properties and Open with. Photo editing, printing, pixel inspection and recycling remain photo actions.

### Continuous browsing

**Implemented in 0.1.3.** Use Left / Right at Fit or Page Up / Page Down at any zoom for a single step. When Windows starts repeating a held key, UltraPXL advances in order on its own timer. Right-click or open the title-bar menu and choose **Speed when holding arrow keys**. Fast (65 ms) is the default. Medium (100 ms) and Slow (150 ms) give each image more time. The setting persists on normal close and has no effect on individual taps, clicks or slideshow timing.

The time is a minimum after the first successful draw of each image or error. Decode, drawing and timer delays can extend it. The viewer never skips a photo to catch up. Releasing the key, minimizing, opening a menu or losing focus cancels the repeat timer. A step already requested can finish. Discrete presses remain queued in order until each gets its own draw.

In 0.1.4 a keyboard step with a photo on screen arms a 75 ms progress timer. The next photo or error can appear immediately. On slower loads, UltraPXL indicates the pending file while retaining the previous picture. Redraws for other reasons, such as window resizing, can show progress earlier. Until the selection matches the displayed photo, image operations such as Copy and Delete remain disabled.

### Zooming back to Fit

**Implemented in 0.1.2.** Zoom-out stops at Fit for the wheel, keyboard, and toolbar. When a step reaches or passes Fit, the image recenters and follows subsequent resizes. The minus button becomes disabled. Further zoom-out input leaves the image stationary. A small image that fits at native size stops at 100%. Ctrl+0 returns to Fit. Ctrl+1 explicitly selects actual pixels, which stays at 100% when the window shrinks.

For example, a 4000 × 2000 photo fits an 800 × 600 canvas at 20%. Scrolling out from 100% stops at 20%. Rotating the photo while in Fit recalculates the scale to 15%. [Viewport tests](../crates/ultrapxl-core/tests/viewport.rs) cover portraits, small icons, and panoramas.

## Browsing a folder

By default, UltraPXL browses the current folder in natural filename order (`2.jpg` before `10.jpg`). It stops at each end and leaves subfolders alone. Local fixed-drive folders refresh automatically after additions, edits, renames and removals. Use **Reload file** (F2) on network and removable drives or if automatic refresh is unavailable.

### Inspect two photos

1. Press **C** to pin a snapshot of the current photo on the left. Browse or open another photo on the right.
2. Use **Ctrl+1** and drag to compare the same relative area at actual pixels. Zoom and rotation are linked. **Ctrl+0** fits each image to its own pane.
3. Press **P** to sample either pane. **H** shows the current photo’s histogram and pauses a playing animation. File commands act on the right-hand selection.
4. Press **C** again to release the pinned frame. Pinning can keep a second full image in memory.

## Files and settings

Right-click a photo or video for **File actions**, including **Show in folder**, **Copy file path** and **Reload file**. Open **View and browsing** for the thumbnail strip, theme, window and mouse options. For videos, **Playback** groups timing and repeat options, **Picture** groups zoom, rotation and decoding, and **Video frame** contains copy and save. For music, use **Playback** for shuffle, repeat, transitions, speed and the sleep timer.

When you choose UltraPXL for a file type in Windows, Explorer can show a format-specific name such as **AVIF image**, **DNG RAW image**, **MP4 video** or **M3U playlist**. Earlier Windows defaults can still reference a shared type such as **UltraPXL image** after an upgrade. Running the portable viewer leaves Explorer registrations alone.

- **Copy image** puts the full image on the Windows clipboard, including rotation, with transparency flattened over white. **File actions → Copy with transparency** supplies a 32-bit DIBV5 for compatible editors. **Copy file path** copies text. Neither command saves an edited file.
- **Delete** asks for confirmation and rechecks the local file identity, size and timestamps before requesting recycling through Windows. Cancel if the path is unexpected or Windows warns about permanent deletion. While a new selection loads, file actions are unavailable.
- **Information** (**I**) shows the containing folder for photos, videos and music. Long paths wrap. Scroll over the panel for more rows. Photos include dimensions, file size, decoder and available EXIF tags. Videos show separate bitrates for the selected video and audio streams. In the music player, choose **Info** for the file name, bitrate and audio format. UltraPXL uses the stream’s declared bitrate when available, then a live measurement that can fluctuate. **Unavailable** means the player has neither value yet.
- **Thumbnail strip** shows three to nine slots depending on window width. Click a tile or turn the wheel over the strip to navigate. Dots indicate a pending preview. An image icon marks an unavailable preview and remains clickable.
- **Print** opens the Windows printer dialog and fits the whole oriented frame on one page. Transparent areas print over white. For an animation, pause on the desired frame first.
- **Settings** lets you change the theme, wheel behavior, arrow speed, slideshow interval, sorting and shortcuts. You can follow the Windows theme, loop slideshows, keep zoom and pan between photos, and set the wheel zoom step to 10%, 20% or 40%. Choose name, date modified, file size or file type and optionally reverse the order. Changing sort reopens the selected file. **F1** lists your current keys.
- On normal close, window placement and preferences are saved in `%LOCALAPPDATA%\UltraPXL\window.ini`. Portable builds use `Data\window.ini` alongside the program. The same directory holds resume history, presets and the local Quick Edit library. To reset preferences, close all viewer windows and rename the INI file.
- UltraPXL keeps no photo history in its settings and runs no library service or telemetry. Opening a file reads its folder and can preload nearby local photos. Prediction skips network drives and detected offline or recall-on-access files. Opening a selected network or cloud file can still fetch data.
- **File actions → Open with** opens the Windows application chooser. **Set as desktop wallpaper** asks before applying the original file to all displays. View-only rotations and the selected page of a multipage file do not change that file.

## Intended state transitions

- **Empty.** Offer Open and drag-and-drop. Hide unavailable metadata and disable commands that require an image.
- **Opening.** Start immediately. Show progress only if a delay becomes perceptible. Keep it unobtrusive and indeterminate unless actual progress is known. During navigation, label any retained image correctly and indicate the pending target separately.
- **Ready.** A new photo starts in Fit with the whole oriented image visible and full detail available. Ctrl+1 switches directly to actual pixels. Wheel zoom keeps the same source point under the cursor unless clamped at an edge. Panning across the photo should reveal detail immediately, without a blurry intermediate image or a loading flash.
- **RAW, HEIC, HEIF and AVIF.** This mode affects only these still images. Under **Settings → Performance**, choose **Efficient** to develop RAWs on demand, **Balanced** to prepare one local RAW ahead, or **Performance** (default) for up to four ahead and a longer history. These modes also allow up to two, four or eight decoding threads respectively for still HEIC, HEIF and AVIF images. Higher settings can use more CPU and RAM. [Resource limits](formats.md#camera-raw) apply automatically.
- **GPU RAW (beta).** Enable this under **Settings → Performance** to accelerate supported Bayer RAWs with the GPU runtime and Direct3D 11. This is off by default. It works in all three browsing modes. Unsupported files and older runtimes continue on the CPU. Changing the setting starts a separate set of disk cache entries within the same 2 GiB limit. Existing images can stay visible until the next decode.
- **RAW disk cache (2 GiB).** This optional setting under **Performance** saves developed images on the local drive so they can reopen faster across sessions. It is off by default. The files contain unencrypted full-resolution pixels. Disabling the option stops use of the cache and leaves existing entries on disk. To clear them, close all UltraPXL windows and remove just the `%LOCALAPPDATA%\UltraPXL\RawCache` folder, or `Data\RawCache` in portable mode. Clear it before sharing a portable folder.
- **Camera preview.** With **RAW camera previews** enabled (the default), a RAW with an embedded JPEG can show a labeled temporary view. Clear this setting to wait for the full image on the next selection. This also turns off camera preview preloading. The thumbnail strip can still use camera JPEGs. The previous picture may stay visible until the preview or developed frame arrives. A drawn preview lets you move to the next file. Image operations and slideshow advancement wait for the developed frame.
- **Error.** Show the attempted filename, reason, and available recovery actions inline. Do not show a modal dialog for every damaged image during navigation.
- **Fullscreen.** Remove window chrome and use the entire display. Overlay controls appear on input and hide after inactivity. Keep them visible during keyboard focus, active dragging, or an open menu. Restore the preceding placement and view mode on exit.
- **Video.** Keep folder position and navigation. Replace photo-specific controls with a seek bar, elapsed time, duration, play/pause, volume, and fullscreen. Keep file navigation distinct from seeking.

## Design review

Review a narrow portrait like the original reference, a panorama, a small transparent icon, an extreme filename, and an empty or failed folder. Test at the minimum width and maximized at 2560 × 1440. The photo should remain the visual focus, every action reachable, and the controls stable while browsing.
