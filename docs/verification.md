# Tests and performance

[Project home](../README.md) · [Product](product.md) · [Interface](interface.md) · [Architecture](architecture.md)

**Status — preview validation.** The workspace covers navigation, sorting, zoom, rotation, image decoding, control geometry, cache pressure, asynchronous navigation, missing files, and stale completions. Run the [development checks](../CONTRIBUTING.md#set-up-a-checkout) on Windows. A deliberate malformed JPEG test can print a decoder diagnostic even when the test passes.

For a fresh checkout, start with the [contributor commands](../CONTRIBUTING.md#set-up-a-checkout) and the [nine-frame smoke test](#benchmark-example). The [0.1.12 measurements](#desktop-results-for-0112) use a larger local collection outside this repository. File numbers such as 068 and 069 refer to positions in that collection. The [first milestone](#first-milestone) and following sections are a test plan, including future features. Performance targets are goals until measured.

Manual checks on the development machine covered a 3840 × 2400 JPEG, a four-photo folder, keyboard navigation, rotation, actual pixels, fullscreen, slideshow advancement, and exit. Launch latency, frame pacing at 180 Hz, and empty-window memory targets remain unmeasured.

## Preview updates

The update tests compare numbered betas in reverse publication order, exclude drafts and mislabeled releases, and prefer a stable release over its release candidate. Run the [signed installer test](../CONTRIBUTING.md#signing-and-verification) with a preview package to exercise the opt-in check, a truncated download, a complete download and opting out again. Use **Settings → About → Version and updates** to check both channels after publication. A beta newer than the latest stable release should stay installed when previews are off.

## Information panels and settings

**Shared controls, Preview 16.** Windows Sandbox at 125% scaling ran Preview 15 and 16 in alternating order. After one warm-up per build, ten measured runs each gave these medians. Each run opened the welcome window and Settings, visited all pages, then measured 16 redraws, 40 switch changes and two passes through nine pages.

| Measure | Preview 15 | Preview 16 |
| --- | ---: | ---: |
| Window ready for messages | 462.8 ms | 462.0 ms |
| Settings ready for messages | 99.7 ms | 95.9 ms |
| Redraw | 6.27 ms | 6.28 ms |
| Page change | 11.66 ms | 11.46 ms |
| Private memory with Settings open | 46.82 MiB | 47.10 MiB |
| Peak working set | 53.86 MiB | 53.77 MiB |

The ranges overlapped. Neither build accumulated GDI or USER handles during the measured loop. An earlier six-pair run overlapped compilation and other tests and included a 4.1 s startup outlier. The table uses the isolated repeat. These timings measure message handling in a VM and exclude media loading.

Separate checks covered the menu and Settings, keyboard input on an equalizer band, the audio speed error state and applying 1.25× video speed with a decimal comma. Windows high contrast checks included the selected queue row and the Quick Edit tool rail. Live monitor changes, screen readers and input method composition still need separate checks.

- In **Keyboard shortcuts**, scroll to the last row, focus **Shortcut** and press a key combination. Check that the selection and scroll position stay put. Test Esc, Tab, a conflicting key, Clear and a single-group reset. Check the saved combination in F1 and in the viewer.
- In **Audio**, drag a band up and down, use the arrow keys to adjust it by 1 dB and choose **Flat**. Check that all ten values return to zero. Save and reopen a custom setting. Test with audio muted and video unmuted, then reverse the two. Check that changing another setting leaves both mute states alone.
- In the shortcut list, F1 guide and long Settings and Quick Edit dropdowns, hover over the scrollbar, drag the thumb, use the wheel and press Page Down. Check the track and focus outline in both themes and high contrast.
- Skip forward and backward in a video, then jump with the number keys. Check that the timeline moves without a second progress bar. With fullscreen controls hidden, confirm that seeking leaves the picture size unchanged.
- Right-click a video and open **HDR processing**. Check each choice against Settings and the next video. Confirm that photo menus exclude video commands. Sweep the timeline in both directions over portrait and landscape videos, then leave the timeline and move the window. Look for a single complete preview with no leftover borders. The native bitmap test alternates aspect ratios and checks both the picture and the cleared margins.
- The distribution test checks media labels in disposable per-user and machine registry hives. Use `-PreviousSetup` to check that upgrades preserve the selected extensions and keep older class labels usable.

In Windows 11 Sandbox at 125% scaling, a dark shortcut list showed four bright samples in 668 readings with the old scrollbar overlay and zero in 668 with the Windows theme. The check sampled the red channel three pixels from the right edge and 30 pixels below the top during rapid hover and drag, counting values above 160. It compared an earlier release preview with a debug build and measures only this visual artifact. The themed scrollbar follows Windows styling. Other Windows builds, high contrast, screen readers and live DPI changes need separate checks.

The same guest exercised shortcut recording, clearing, cancellation, slider dragging and preset selection in light and dark themes. On a flat band, Up followed by one upward wheel step produced +1 and +2 dB respectively. A one-minute silent video jumped to 30 seconds and skipped back to 20 seconds without an extra progress bar.

When testing the [information panel](interface.md#files-and-settings), use a long folder path and check the last row after scrolling. Switch audio tracks in a multi-track movie, open a video without audio and try a music queue with different codecs. A video without a declared stream bitrate can show **Unavailable** until playback yields a sample. Short or paused clips may never supply one. The viewer keeps audio and video rates separate and does not scan the file to estimate them.

In Settings, check that **? Help** follows the selected section and resetting Performance leaves Photos unchanged. Verify an existing audio shortcut on **I** still works after upgrading.

### Settings redraw benchmark

Compare optimized builds against `9194ddc` in the same Windows Sandbox session at 125% scale, using an empty viewer and the same portable preferences. Discard the first run of each build and alternate launch order for six more pairs. After warming the pages, time 16 synchronous full redraws, 40 alternating check states with redraw, then two circuits of all nine pages. The table shows median per-operation times across runs. CPU time covers the whole sequence.

| Operation | Original | Shared widgets and tiled panels |
| --- | ---: | ---: |
| Full redraw | 14.05 ms | 6.52 ms |
| Switch state and redraw | 18.90 ms | 8.35 ms |
| Page change | 18.67 ms | 12.52 ms |
| Process CPU time | 1,258 ms | 609 ms |
| Private memory with Settings open | 46.75 MiB | 46.81 MiB |

Moving control drawing into Rust widgets alone showed little change in a separate comparison (12.53 to 12.15 ms per full redraw). Most of the improvement came from drawing a small rounded tile and extending its straight edges. Each large surface uses a temporary bitmap, a device context and nine copies. Small panels, overlapping borders and failed copies retain full-path drawing. A further 72 page changes and 90 redraws left both builds at 28 GDI and 182 USER handles.

Compare all nine pages, both themes, shortcut recording and reset, keyboard focus, scrolling, hover, pressed and dropdown states, and the equalizer. All 17 captured pairs matched pixel for pixel. The offscreen test compares both drawing paths at 100%, 125%, 150% and 200%. These timings cover synchronous work. Display latency, live moves between monitors and assistive technology require separate checks.

### Quick Edit resize and export fields

Run `cargo test --locked -p ultrapxl-desktop editor::`. The hidden native dialog test uses a 1200 × 800 source. At 50%, the width should read 600 and the height 0 (automatic). Enter 300 for width, then 400 for height. The width must return to 0 and the percent to 50. Unlock proportions, set both dimensions, then enter 100%. Both fields should reset to 0 and the lock should turn on.

The form tests cover rotated crops for photos and videos, label changes and slider precision. The export test checks the available encoder choices against the planner. These checks cover control state and planning. Use the [editor harness](../tools/Test-Editor.ps1) for project round trips and the separate export tests for encoded output.

### Shared dialog controls

Compare the F1 selection and shortcut columns with Settings. Check the focus underline on editable values in Settings and Quick Edit. Verify that the caret and text selection remain native and that an invalid value keeps its warning color. Check the About panel, a dropdown, and the hover and pressed states of a switch before and after a theme change.

In a Windows Sandbox comparison at 125% scale, the About image and the switch hover, press and dropdown captures matched exactly. No bright flashes were detected in 300 scrollbar samples per build during three drags using the red-channel check above. This samples one point. It cannot exclude transient artifacts elsewhere. Six alternating pairs measured 8.53 to 8.35 ms per switch update and 12.59 to 12.69 ms per page change. Both builds kept the same GDI and USER handle counts after the stress loop.

The first comparison measured 6.27 to 6.60 ms per General repaint and 46.74 to 47.13 MiB of private memory with Settings open. A repeat used eight new alternating pairs. Warm each page with three redraws, then average 36 synchronous redraws per page and compare medians across pairs. General went from 6.41 to 6.48 ms, Audio from 9.72 to 9.80 ms and Keyboard shortcuts from 5.48 to 5.64 ms. The small extra cost buys consistent selection, focus and text layout. The shared widgets did not produce a further speedup.

A separate optimized Windows probe compared the current drawing path with a Direct2D DC render target, reusing a factory, target and brush. Each draw bound the DC, drew the background and two rounded fills, then ended the draw. The table gives median microseconds per draw across six alternating batches on the same memory DC.

| Area at 125% | Current drawing | Direct2D DC target | Draws per batch |
| --- | ---: | ---: | ---: |
| 904 × 720 panel | 345 | 1,476 | 40 |
| 220 × 38 control | 86 | 877 | 500 |
| 146 × 42 control | 76 | 977 | 500 |

The DC path changed edge pixels and took longer for all three sizes. The viewer's Direct2D swap chain was outside this test. A separate redraw cost check on a hovered switch took 8.5 ms for 12 synchronous repaints and 48.7 ms for 72. This estimates the work of six frames per transition without measuring animation smoothness. Hover feedback remains immediate.

### Settings startup and audio keyboard navigation

Compare Preview 9 and Preview 10 release builds in Windows Sandbox at 125% scale. Launch the portable viewer without a file and press Ctrl+comma. Measure until the visible dialog responds to a synchronous message. After one warm-up pair, alternate build order across six pairs. The table gives medians. A first visit starts on General, goes to Video and then to Audio. Repeat visits cycle through all pages after warm-up.

| Measurement | Preview 9 | Preview 10 |
| --- | ---: | ---: |
| Open Settings on General | 144.94 ms | 96.24 ms |
| First visit to Video | 13.74 ms | 34.91 ms |
| First visit to Audio | 22.21 ms | 56.91 ms |
| Page change after warm-up | 12.48 ms | 11.17 ms |
| General redraw | 6.23 ms | 6.53 ms |
| Switch and redraw | 8.29 ms | 8.33 ms |
| USER handles before visiting playback pages | 183 | 114 |
| Idle private memory before opening Settings | 46.07 MiB | 45.99 MiB |
| Peak working set during the run | 53.73 MiB | 53.69 MiB |

Deferring hidden playback controls moves some work to the first visit. Opening both pages in succession can use up the entire initial saving. The active playback page is created with the dialog when opening Settings during playback. During silent MP4 playback the median fell from 153.83 to 123.59 ms across five openings per build. During silent MP3 playback, the first five openings went from 136.69 to 144.46 ms. Adding three more runs of five openings per build brought the combined medians to 135.15 and 119.74 ms. These figures measure dialog responsiveness. They do not measure decoding, frame presentation or audio start time.

All 19 screenshot pairs matched, including direct playback entry, both themes, hover, pressed, dropdown, scrolling, reset and equalizer states. After 72 more page changes and 90 redraws, both builds remained at 28 GDI and 182 USER handles. A separate bitmap cache saved only about 0.15 ms per full redraw in an instrumented trial and was dropped. Check live monitor changes and assistive technology separately.

For keyboard regression checks, open each audio panel and use Tab and Shift+Tab to cross the close button and reach the other controls. Check that a stationary pointer does not override the focused hint. Change the play shortcut and verify the hint shows it alongside Space. In Settings, change playback values, switch pages, then save. Repeat without visiting either playback page and verify that saved values are preserved.

### Settings help and licenses

Open **? Help** from each Settings page. Use F1 inside Settings to check that the right topic opens, then press F1 again to check that the dialog does not open recursively. Text should start unselected. Try Ctrl+A, Ctrl+C, Ctrl+Home and Ctrl+End. Check the close button with the mouse and with Tab and Space. Escape should return to the draft. Change the theme without saving and open Help again. In About, scroll to the optional runtime notices at the end of the licenses.

Preview 11 passed these checks in Windows Sandbox at 125% scale. After 24 additional opens and closes, the viewer stayed at 35 GDI and 190 USER handles. The release executable grew by 12 KiB compared with Preview 10. The hidden dialog test checks that a system color notification preserves selection and scroll position. Live high-contrast changes, screen readers and moving between monitors with different scaling still need separate checks.

### Scrollbars in shortcut lists and Settings help

Compare Preview 11 and Preview 12 in Windows Sandbox at 125% scaling. In Keyboard shortcuts, drag the thumb down 72 pixels, then to the bottom. Scroll up one wheel notch, press End, then Home. Both builds reached the same top row indices (6, 14, 11, 14 and 0). Dragging preserved the selection. Check all three shortcut groups, both themes, the F1 guide, the general Settings page after leaving the list, and a scrollable license. Confirm that text remains selectable.

Across three more drags, all 300 samples three pixels from the right and 30 pixels below the top of the dark track matched the panel background. This check covers one location. The drawing window costs one USER handle per decorated dialog. Another 72 page changes and 90 redraws left the viewer at 28 GDI and 183 USER handles. High contrast, assistive technology and live monitor transitions need separate checks. Dropdown popups keep their native scrollbars.

## Distribution preview

The initial 0.2.0 viewer imported `VCRUNTIME140.dll` and failed to start on a Windows installation without it. The [dependency check](../tools/Resolve-NativeRuntime.ps1) rejected that executable. The rebuilt x64 viewer, setup, mpv and FFmpeg passed the import check. In both an extracted portable copy and an isolated all-users install, a Sigma fp DNG decoded through LibRaw at 1936 × 1090. The running viewer loaded both LibRaw DLLs and all four VC++ and OpenMP dependencies from its own `raw` directory.

The hosted release job initially exited during FFmpeg startup. Both pinned media executables import `vulkan-1.dll`. Packaging now verifies the loader and license, and checks both executables’ version responses before running media tests. The player tests use the same private loader as the full packages. The hosted video test uses a D3D11 WARP surface and a null audio sink. The regular desktop test still uses the local display and audio paths. The distribution check decodes a PNG with installed mpv and portable FFmpeg.

Both install scopes passed install, verify, repair and removal with disposable registry hives and redirected folders. A shared upgrade failure rolled back without changing the separate user install. A silent per-user upgrade from the original 0.2.0 package retained the selected extensions. The native wizard was exercised at 125% scaling, including switching scope, choosing file types and completing a shared installation. A separate offline Windows Sandbox run confirmed the system lacked `VCRUNTIME140.dll` before and after testing. The portable ZIP and both actual installation scopes opened a PNG, decoded a DNG through LibRaw, ran mpv with null output and converted a PNG to BMP with FFmpeg. Both installs registered shortcuts, preserved the PNG default, passed repair and uninstalled through their maintenance executables. The guest account was already elevated. UAC approval and cancellation, a second account, the Installed apps UI and physical GPU coverage still need separate testing.

The 0.2.0 preview was compared with the saved `cc218d4` release on the same Windows desktop. The [benchmark](#benchmark-mode) used Fit only, a 65 ms dwell and a forward and reverse route through ten JPEGs from 1.1 to 90.4 MP. Three runs per binary alternated which build went first. Each traversed positions 1–10 then 9–1. All 57 positions and decoded dimensions per build matched. No frame comparison or physical display timing was performed in this run.

| Metric | Before distribution changes | 0.2.0 preview |
| --- | ---: | ---: |
| Median wait plus Fit draw | 101.02 ms | 100.86 ms |
| 95th percentile wait plus Fit draw | 159.32 ms | 161.12 ms |
| Maximum total working set | 555.1 MiB | 555.5 MiB |
| Maximum sampled private working set | 520.7 MiB | 521.1 MiB |

These are short local measurements, including initial selections, with `wait_us + fit_draw_us` from the hidden 1440 × 940 renderer. A 65 ms dwell is the requested interval and does not bound decode latency. The small changes in each direction do not establish a speed improvement. The benchmark bypasses normal preferences and automatic checks. Recheck installed idle use and downloads separately.

The [distribution check](../tools/Test-Distribution.ps1) compares portable and installed payloads in a temporary setup hive and verifies settings in a fresh portable directory. Run the [release checks](../CONTRIBUTING.md#publish-a-windows-release) with the signed installer to test the Rust verifier against the offline signer. The local stream test rejects a truncated transfer, verifies the complete file, honors the manual preference and rejects reinstalling the same version. A separate test changes the version, platform, key and payload. The live GitHub check returned no published release.

The final workspace passed 306 standard tests in each profile. Separate checks covered video switching, audio seeking, the two optional editor export tests and silent native editing for all three media kinds. The setup and ZIP carried equivalent viewer and media files. Portable settings and 48 ordered browsing steps passed. A second test used the prior viewer in a synthetic 0.1.26 SetupWeave package. The silent upgrade waited for a running benchmark to exit, retained three explicit Open with choices including `.dvr-ms`, verified 0.2.0 and uninstalled inside the isolated hive.

Before publication, exercise an older installed copy through a real release download on a clean Windows machine. Include a slow connection, multiple viewer windows, interrupted installation and removal. The private-hive checks cannot establish Windows reputation prompts, a real registered user's settings or hosted runner behavior.

## Window reuse and Explorer

Run [Test-Windows.ps1](../tools/Test-Windows.ps1) against a release with the media tools. It creates a temporary portable profile, silent tracks and short videos. The native test passed separate photo launches, same-type and recent-window reuse, a disabled owner, a forced new player, playlist replacement, queue append and six simultaneous song launches. Reopening a playing track preserved its position and queue. Music paused across video replacement and resumed on close. With two videos open, closing one kept music paused until the other ended naturally.

In Windows Sandbox, both per-user and all-users setup registered the expected icon resources for PNG, MP4, WAV, MP3, M3U and UltraPXL projects. Both scopes passed verification, Explorer Play and Add to queue, minimized player reuse and uninstall. The per-user test also selected the first and third files in Explorer and confirmed that Next skipped the unselected track and wrapped. Saving **Window behavior** changed the next launch without restarting the viewer. The app and music title icons were checked in the installed viewer.

The installer tests used a local SetupWeave build with association verbs. Select audio extensions in setup to exercise the menus. Explorer can issue separate Play requests for each item. Requests less than one second apart share a selection, so two deliberate rapid Play commands can also combine. These checks leave Windows default apps alone and do not measure how quickly Explorer refreshes an existing icon cache.

With **Reuse most recent window**, Explorer's first Play request used to lose its selection marker when a photo window switched to music. A second request then replaced the first track. The regression test opens a photo and sends two Play requests. A separate Windows Sandbox check selected the first and third songs in Explorer. The same process played the first, advanced to the third and wrapped to the first.

### Media icons and taskbar grouping

With the original grouping, Windows Sandbox combined an open photo, song and video under one landscape icon. The updated build showed a separate landscape, musical note and play button on the taskbar and in Alt+Tab. A second audio and video window joined their respective groups. With recent-window reuse enabled, 18 consecutive changes between music, video and photos stayed in one process. The native test checks icon changes on the same window handle. A hidden-window regression test reads back the group and relaunch properties and checks that all are cleared on returning to photos.

During a concurrent build the previous 1.5-second handoff limit allowed extra windows on a busy desktop. A launch now waits up to four seconds for the receiving window. A disabled or unresponsive viewer can still cause a separate window. This check used an unpinned app and silent local files. Existing user pins and shell icon caches were not modified.

### Explorer editing and thumbnail badges

In Windows Sandbox, a portrait MP4 initially showed the main landscape badge over the video thumbnail. Upgrading the installer changed the badge on that same thumbnail to the violet play button. A fresh copy also showed the video badge. The test checked the registered overlay resources for PNG, DNG, MP4, WAV, M3U and project files. Removing the video badge registration and edit command in the disposable guest and running repair restored both. Uninstall removed the entries for both installation scopes.

Explorer’s **Edit with UltraPXL** action opened a PNG, MP4 and WAV directly in Quick Edit while a music player stayed on the same track. Playlists and projects had no extra edit action. [Test-Editor.ps1](../tools/Test-Editor.ps1) checks direct launches with and without saved edits, no extra viewer, clean exit and unchanged source bytes.

## Settings and playback preferences

The hidden Win32 dialog tests check page visibility, overlapping controls, tab order, input validation, per-section reset, saved EQ presets and independent shortcuts. Preference tests cover earlier profiles and round trips for the new options. Run `cargo test --locked -p ultrapxl-desktop -- settings::tests optional_media video_bindings_drive autoplay_applies`.

A release run with isolated preferences exercised the welcome screen, photo, muted video and a digitally silent audio track. All seven sections were checked at 125% scaling. The Video and Audio sections opened automatically during playback. Changing speed, seek steps and other options retained each active player process. Cancel discarded resets, invalid input returned to its section, and separate playback values survived exit and relaunch. With **Play on open** off, a 1.2-second clip stayed selected for over 2.5 seconds. The remapped play key then started playback and **Play next video** advanced to the second file.

Opening Settings from the welcome screen launched no decoder. During twelve open and cancel cycles the three samples after cycles 1, 5 and 9 each showed 201 handles and 20.6 MiB working set. This short run covers dialog reuse on one display. Check mixed-DPI transitions, assistive technology and device-specific audio latency separately. Windows file associations were left unchanged.

## Local audio playback

Run [Test-Audio.ps1](../tools/Test-Audio.ps1) with the [optional mpv setup and FFmpeg](../CONTRIBUTING.md#video-setup). The generated test library stays under `target`. Worker tests use the null audio output. Calibration tones are processed through a pipe or rendered to raw PCM files. Native shutdown checks open a digitally silent MP3 with isolated preferences. No listening-level change is required.

### Track changes and metadata

Compared against the release saved at `7c6bbba`. Run the ignored `decoded_audio_replacement_replies` test with the fixtures and null output from Test-Audio. Four runs per build each opened MP3, switched to FLAC, then Opus, and went back in reverse order for four cycles. The test waited 80 ms between selections and checked the reported codec for each file.

| Time to receive file-loaded and the matching codec | Saved worker | Worker waiting on replies |
| --- | ---: | ---: |
| Initial open, median of four | 59.0 ms | 29.1 ms |
| 64 replacements, median | 27.0 ms | 3.1 ms |
| 64 replacements, p95 | 29.9 ms | 3.2 ms |
| Median sampled peak working set, test and player | 38.8 MiB | 38.9 MiB |

The measurement ends when the worker delivers the events to the consumer. Clock ticks, UI painting and the first audible sample are separate. While waiting for a manual load, a new command can arrive during a pipe read with a 12 ms timeout. The regular playback cadence resumes after the matching snapshot, a failure or the end of the interaction window. The player also passed the rapid reversal, gain, gapless output, seek and close checks.

Startup varied more than switching. In a separate native test with fresh portable copies, the combined working set of the viewer and player after pausing the same silent MP3 was 239.4 MiB on the saved build and 240.7 MiB on the updated build. The second launch measured 103.2 and 103.1 MiB respectively. The player process accounted for about 122 MiB of the drop on each build.

### What was exercised

- **Decode and seek** — 24 generated inputs reached the null output, advanced and sought to two seconds. The set covers AAC in ADTS and M4A, ALAC in M4A, MP3, MP2, WMA v2, 24-bit WAV, AIFF, CAF, AU, FLAC, FLAC in MKA, WavPack, TTA, Vorbis, Speex, Opus in Ogg and WebM, AC-3, E-AC-3, DTS and stereo DSD64 in DSF and DFF. The 192 kHz FLAC reported eight channels. A separate 96 kHz FLAC reported 24-bit source depth. Five additional [FFmpeg lossless](https://fate-suite.ffmpeg.org/lossless-audio/), [Musepack](https://fate-suite.ffmpeg.org/musepack/) and [AMR](https://fate-suite.ffmpeg.org/amrnb/) samples passed the same checks. They covered APE, TAK, Musepack SV7 and SV8, and AMR-NB. The APE and TAK inputs are partial files, so this only verifies their opening seconds.
- **Signal checks** — Two consecutive one-second 48 kHz FLAC files rendered 96,000 mono samples with both halves matching within three sample units. At 1.25× the render contained 76,798 samples. A 1 kHz tone with a peak of 4,095 fell to 2,052 through the −6 dB equalizer band and 2,048 with a −6 dB track ReplayGain tag. At 200% the same signal peaked at 8,190. A deliberately overloaded render peaked at 32,113 on the signed 16-bit scale. A separate 30-second 520 Hz tone produced 1,600 peak bins and 600 spectrum frames with the expected dominant band.
- **Session checks** — The real worker exercised album art, LRC seeking, speed, mute and level changes, repeat, automatic transition, overlapping decks, sleep expiry, queue edits, rapid reversals, end and replay, two tracks from a CUE sheet and corrupt-file recovery. Unit tests cover local playlist order, duplicates, lyric offsets, queue selection, settings bounds and control geometry. The actual window was checked in both themes, with the queue, equalizer, mini player, fullscreen, seeking, minimizing and mixed JPEG → MP3 → JPEG navigation. Windows returned a 109,405-byte artwork stream with the expected title. Its Next command advanced the viewer and the art cleared on the next, artless song. The worker wrapped an A–B loop twice in a CUE excerpt, then sought out of the loop. A simulated output disappearance paused the session and selected automatic output. A silent M4B reopened near its saved 25-second position with a remapped queue key, 23-second step and 1.37× speed.
- **Live audio scrubbing** — The null-output test reads mpv’s playback clock while the pointer is still down. It reverses direction 200 times, holds at the end, returns to the middle, seeks while paused and changes songs during a drag. It also checks silent 50 and 160 ms previews and release-only seeking on the same player. A queued end event previously stopped playback after a reversal. Filtering older notifications until the seek reply fixed that case. A native release run used a silent MP3 with timed lyrics. The active line followed a drag from the opening to 42 seconds before release. Across 480 further pointer moves the paused playhead settled within one pixel of release and stayed there. Capture cancellation and changing tracks mid-drag also passed. The default 90 ms preview interval limits decoder work during continuous motion. These checks cannot measure audible latency on a particular device.
- **Scope** — These checks establish sample continuity for the generated pair and correct control flow for the tested sessions. Real-device gaplessness, perceived crossfade quality, Bluetooth latency, physical endpoint changes, every tag dialect and multi-hour listening sessions need separate checks. Analysis is a bounded mono summary of the source and does not reflect output gain or effects.

### Resource observations

Two six-second playback samples per build compared `836613d` and the updated x64 player at 1,100 × 670 with the same silent MP3 and embedded art. The viewer and playback process together used 2.86–3.39% of one logical processor before and 0.78–1.56% after. Working set rose from 94.8–94.9 MiB to 96.0–96.4 MiB. Paused CPU rounded to zero in both builds. Minimized samples ranged from zero to 0.78%. These short samples exclude transient analysis and overlapping outputs.

A separate release run alternated 48 track changes with seeks on the same playback process. Combined handles held at 853, with 98.0 MiB working set halfway and 98.3 MiB at the end. No child remained after exit. Eight closes during startup and artwork extraction also left no player. A five-minute debug run included 60 observed title changes, spectrum toggles, queue interaction and minimization on one worker. Its sampled combined working set peaked at 121.8 MiB. Use `-EnduranceSeconds 300` to exercise automatic transitions, rapid reversals, spectrum toggles and seeks with silent files and write periodic process samples to `endurance.csv`.

A generated 31-minute stereo 96 kHz, 24-bit silent FLAC produced five waveform updates in 1.78 seconds. Reopening the same revision reused the completed summary. In a release test with 50,000 entries, initial search took 8.8 ms, a subsequent search 1.0 ms, export 30.4 ms and reload 23.5 ms. The native window opened a separate 50,000-entry M3U8, filtered it to the last item and played that selection. Dragging a row in a three-song queue changed which track played next.

Four alternating release trials per build compared `836613d` and the updated build on six JPEGs from 600 × 900 to 4096 × 3072 at 65 ms dwell. All eleven positions and dimensions matched in each round trip. Median subsequent wait plus Fit submission was 1.58 ms before and 1.53 ms after. Median peak total working set was 157.4 and 156.3 MiB. Individual idle captures measured 131.4 and 115.4 MiB. Fit and actual-pixel canvas captures of the 4096 × 3072 JPEG matched byte for byte, with no media children. Short local runs cannot establish a universal performance difference.

## HDR video checks

Compare the same silent 10-bit HEVC grayscale ramp tagged in turn as SDR BT.709, BT.2020 PQ and BT.2020 HLG. On a Windows SDR output with mpv af4a2cd749, the old scaled opening preview gave a green sample of 114/255 for the same patch on all three clips. Player window captures gave 116 for SDR, 72 for PQ and 106 for HLG under Automatic. The Off filter gave 116 for both HDR clips. These are digital samples from the player. They do not measure panel luminance.

Test-Video checks the preview cache and changes between SDR, PQ and HLG in both directions. For an interactive check, disable **Play on open**, switch **HDR processing** while paused, and reopen the files. Automatic and HDR passthrough should never show an unprocessed HDR preview. On an SDR output, compare the tone-mapped opening with the first playback frame. On an HDR or unidentified output, wait for the player. Off allows a scaled HDR preview when the base layer has usable colors. Confirm that changing back to Automatic removes that preview and that the brief HDR label only appears once per opening, including when resuming a saved position. Check HDR passthrough on a physical HDR display with Windows HDR enabled, then move the window to an SDR output to check the automatic fallback. Physical HDR output remains unverified.

### HDR opening preview comparison

Two passes per local release build used the same four silent 960 × 540 10-bit HEVC ramps in SDR, PQ, HLG and SDR order. With HDR processing Off and playback paused, each pass moved forward and backward twice, allowing 700 ms between switches. The timer started at navigation input. The first-picture estimate used a sampled center patch of the preview or the appearance of the native playback surface, whichever came first. The playback column uses surface visibility. Neither includes physical display refresh. These are warm switches, excluding a cold launch.

| Off mode | HDR switches | Median first picture | Median playback surface | Highest sampled working set per run | After 5 s idle |
| --- | ---: | ---: | ---: | ---: | ---: |
| HDR previews withheld | 16 | 54.4 ms | 54.4 ms | 232 / 225 MiB | 205 / 201 MiB |
| Previews enabled, before adding the label | 8 | 19.7 ms | 44.0 ms | 296 MiB | 260 MiB |
| Previews and HDR label | 16 | 25.1 ms | 40.8 ms | 279 / 238 MiB | 249 / 211 MiB |

The final preview arrived before playback on 14 of 16 HDR switches. The slowest playback surface took 124 ms versus 79 ms previously. The working set includes the viewer and its child processes, sampled after switches. The preview cache still holds at most three pictures. Seven patches of a PQ color-bar clip differed by at most 3 of 255 per channel between the scaled preview and Off playback. These earlier builds withheld HDR previews in Automatic and passthrough. Test the upper-left processing message on open and reversal, with and without a saved position, and check that seeking does not repeat it.

### Dolby Vision and cached HDR playback

Eleven portrait HEVC Dolby Vision profile 8 clips had an HLG-compatible base layer. mpv reported PQ for all eleven. With the original single filter, disabling Dolby Vision restored HLG on output, so the renderer still tone-mapped the picture. After separating metadata removal from retagging, all eleven reported BT.1886 with processing Off, both paused and playing. Returning to Automatic restored PQ. A plain HLG clip also switched correctly. On an SDR display, downsampling the opening picture and player capture to 27 × 48 pixels gave mean absolute RGB differences of 5.0–6.4 levels out of 255 per Dolby Vision clip before the fix and 1.1–1.7 after it. The plain HLG clip measured 1.1 in both cases.

Two runs per release build used the same four Dolby Vision videos with processing Off. Each run moved forward and back twice, pausing 480 ms between inputs. The builds differed in whether playback used the cached transfer at load time. All 12 switches per run followed the selected order. Timings use the first-picture and surface checks above. Memory samples include child processes.

| Off mode | Median first picture per run | Median playback surface per run | Highest sampled working set | After 5 s idle |
| --- | ---: | ---: | ---: | ---: |
| Apply the fix after decoding | 19.2 / 21.7 ms | 42.1 / 44.8 ms | 315 / 326 MiB | 254 / 251 MiB |
| Apply the fix when loading a verified HDR neighbor | 21.4 / 19.8 ms | 30.5 / 30.2 ms | 384 / 325 MiB | 295 / 254 MiB |

Playback became ready sooner. The first-picture times overlapped. The first run of the cached build used more memory, and its slowest switch took 73 ms. Three separate launches with a warm shader cache showed the first picture in 234–236 ms and the player surface in 310–328 ms. The optimization requires a matching cached file revision, so it does not accelerate a fresh launch. The real-player tests also check that a mismatched revision leaves HLG alone and a matching PQ entry reaches BT.1886 before the first restart.

A final forward and reverse pass through all twelve files preserved order in Off and Automatic. With Off, median first picture and playback surface times were 22 and 41 ms. Automatic waited for playback, with a median of 36 ms. In a separate launch after clearing only the test profile’s shader cache, the preview appeared at 235 ms and the playback surface at 604 ms. The next two launches showed previews at 245 and 225 ms and playback at 319 and 306 ms. First launches can vary substantially with system load and runtime setup.

### Profile 5 and first-frame checks

Compare Dolby’s [Profile 5](https://ott.dolby.com/OnDelKits/DolbyVision_OSS_Media_Kit/clear/color_pattern_24_dvhe_05_1920x1080.mp4) and [Profile 8.1](https://ott.dolby.com/OnDelKits/DolbyVision_OSS_Media_Kit/clear/color_pattern_24_dvhe_081_1920x1080.mp4) patterns paused, switching back and forth with processing Off. Profile 5 formerly showed pink in place of red and a yellow cast in the neutral background, including in the preview. Keeping the Dolby Vision matrix with BT.1886 output restored the color groups. A background patch changed from RGB (24, 18, 0) to (40, 40, 41). The incompatible preview no longer appeared on three reversals each with hardware and software decoding. Profile 8.1 retained its original colors. Changing modes while paused preserved the playback surface. Check the selected profile in Info and toggle Automatic while paused.

A separate libplacebo filter in the silent preview decoder took 522–771 ms to reach playback restart on the two patterns and two synthetic ramps. Its mapped pattern images differed from the main renderer by up to 20 levels out of 255 per channel after area scaling to 96 × 54. That experiment was excluded. Those builds still waited for the playback renderer in Automatic and passthrough.

Two alternating passes per release build used the same 12 HDR files in both directions, with 240 ms between switches. Each pass measured input to a visible player surface over 22 ordered transitions, without polling image pixels. The second build deferred metadata-only redraws during opening. The display was SDR, so selecting passthrough exercised the Automatic fallback.

| Mode | Median before, ms | Median after, ms | Highest sampled working set before / after | Idle after 850 ms before / after |
| --- | ---: | ---: | ---: | ---: |
| Automatic | 31.5, 34.4 | 30.9, 30.3 | 296 / 296 MiB | 256 / 256 MiB |
| Passthrough fallback | 33.6, 32.9 | 30.3, 30.2 | 265 / 268 MiB | 230 / 233 MiB |
| Off | 29.1, 32.5 | 25.3, 29.8 | 382 / 380 MiB | 265 / 264 MiB |

In a separate comparison, retaining the last three deliberately withheld file revisions reduced distinct child processes observed during navigation from 43 to 29 on both passes in Automatic and passthrough fallback. No frames are stored for these entries. Median playback times overlapped at 30–33 ms. Sampled working sets peaked at 265 MiB before and 296 MiB after, with idle samples of 230 and 257 MiB at most. These short runs measure work avoided and do not establish a consistent memory or latency gain from remembering exclusions.

The combined build followed the same 12 files in both directions with 290 ms between inputs. Median first picture and playback surface times were 23 and 35 ms with Off. Automatic showed playback at a median of 37 ms. Its slowest switch took 134 ms. This check ran during a release test build and includes background load. Neither timing represents a guarantee.

### Tone-mapped opening pictures on SDR displays

The following comparison used the same Windows SDR output, saved optimized builds, muted and paused playback, and a warm shader cache. Automatic used the same playback settings in both builds. The new build also prepared [a small SDR rendering](color-management.md#hdr-video-playback) of eligible local HDR files. The timer stopped at the first sampled picture or a visible playback surface, whichever came first. The surface time is recorded separately. These estimates exclude physical display latency.

| Automatic, median per run | Earlier first picture and playback | New first picture | New playback surface |
| --- | ---: | ---: | ---: |
| Launch, H.264 HLG | 275 ms | 259 ms | 308 ms |
| Launch, rotated HEVC Dolby Vision 8.4 | 294 ms | 260 ms | 304 ms |
| Next and Previous, run 1 | 39.3 ms | 19.3 ms | 31.8 ms |
| Next and Previous, run 2 | 38.0 ms | 18.7 ms | 34.0 ms |

Each launch row used six fresh processes per build in alternating pairs. The preview competed with playback during startup. Even though the picture appeared earlier, the player surface appeared 10–33 ms later. The first launch with an empty shader cache can take much longer. Two passes per build navigated the same 12 portrait clips forward and back, pausing 250 ms between switches after the first step. All 44 selections per build stayed in order. The mapped preview appeared before playback on 43 of 44 switches. A separate memory pass sampled the viewer and its children during navigation at roughly 12 ms intervals. The highest observed working set rose from 333 to 379 MiB. After five seconds idle the samples were 219 and 220 MiB. Peaks can vary with sampling and concurrent work.

A separate pass with 550 ms dwell compared 589 positions per preview with the paused player on all 12 clips. Mean absolute RGB differences ranged from 1.6 to 3.0 levels out of 255 per clip. The mean signed difference stayed within 1.2 levels. PQ and HLG ramps and Dolby Vision Profile 5 and 8.1 patterns also showed mapped previews on the SDR output. Reduced detail can be visible before playback. This does not establish a pixel match or validate an active HDR monitor.

With muted autoplay enabled, 22 rapid selections per mode followed the same forward and reverse order in Automatic, Off and passthrough fallback. This check verified the selected title after each input and a visible player at the turnaround and end. It did not require every intermediate video to finish loading. Run the playback test with the viewer’s per-monitor DPI awareness so a scaled desktop does not enlarge the hidden preview window.

## Local video playback

The Windows x64 development build passed 254 standard tests in each profile, formatting and Clippy. The release viewer and the earlier extracted portable build passed the native 48-step held-key check at 65, 100 and 150 ms, photo input and feature checks. Isolated installation and removal passed with and without the video folder. The ZIP includes the setup script, with the third-party executable downloaded separately.

Run [Test-Video.ps1](../tools/Test-Video.ps1) after [video setup](../CONTRIBUTING.md#video-setup). It generates a silent gallery under `target`, opens each movie with the real embedded player, requests an exact seek to 1.75 seconds, checks for resumed decoding and expects a broken MP4 to fail. A sampled playback position after restart can be later than the target. The samples covered these combinations with mpv af4a2cd749 and FFmpeg 065ec55e1 on an RTX 4070.

| Container | Stream | Observed path |
| --- | --- | --- |
| MP4, M4V, MKV | H.264 | D3D11VA |
| MKV | HEVC | D3D11VA, also checked a separate 3840 × 2160 30 fps clip with a Unicode filename |
| WebM, MP4 | VP9 in WebM, AV1 in MP4 | D3D11VA |
| AVI, WMV, MOV, FLV | MPEG-4 Part 2, WMV2, ProRes, FLV1 respectively | Software |
| TS, MPG | MPEG-2 | Software |

With `-SwitchRounds 6`, the test opened 108 clips on one player connection in alternating forward and reverse order. Each clip had to seek to 1.25 seconds, advance and report the expected codecs. The additional combinations were VP8/Vorbis in WebM, FFV1/FLAC in MKV, H.264/AC-3 in MP4, MPEG-4 Part 2/MP3 in AVI and HEVC/E-AC-3 in MKV. Across 107 replacements the median time to the first playback restart with refreshed properties was 63 ms and the 95th percentile was 124 ms. This excludes the viewer's selection and display work.

The 720p MP4 carried 48 kHz AAC and a matching SRT sidecar. A second MKV switched from AAC to 48 kHz Opus and selected embedded SubRip. Both reported WASAPI output. Sampled absolute mpv audio/video clock offsets after seek and track selection ranged from under 1 ms to 4.1 ms across two release runs. The test uses digitally silent audio and starts muted. This checks stream selection, decoder output and internal timing. It cannot verify audible quality, speaker routing, physical sync, drift over long recordings or display pacing. Other extensions, profiles, damaged indexes and hardware combinations remain conditional.

### Video thumbnails

Nine copies of an HEVC MKV showed only play badges when Windows supplied no thumbnails. With the mpv fallback, all nine showed frames in the same release window. A static SVG in that folder rendered in both the strip and the main view. A separate run followed 24 rapid forward and reverse steps in order. Two seconds after switching to the SVG, no player or preview process remained.

The original fallback assumed a 128 × 80 frame. A 90° display rotation produced 80 × 128 pixels after scaling, so the byte count still matched while rows appeared as repeated bands. A release window reproduced this on 10-bit H.265 MP4. After using the encoded dimensions, the portrait preview matched playback in the same nine-file gallery. This run also showed previews for H.264 MP4 and a raw `.h265` stream.

The silent test checks whole rows of red and blue on 90° and 270° H.264 and H.265 MP4 previews, away from the color boundary. It also checks 128 × 72 output, opacity and red and blue regions for the twelve landscape clips. The broken MP4 returned no preview. Low memory, cancellation or the three-second decode timeout can leave a play badge.

Three alternating release trials measured time from window creation until nine 480 × 270 HEVC tiles each showed the expected center color. The median fell from 616 ms at `f5d0801` to 438 ms with one fallback decoder per strip pass and a revision cache. A corrupt middle file left eight correct previews. No decoder remained 400 ms after switching to the adjacent SVG.

The timeline uses a separate silent decoder. A hidden debug window with mouse-leave tracking disabled for synthetic pointer input showed preview frames across seven positions, rapid reversals and a 4K clip. The release test exercises extraction with real mpv. Check pointer entry and exit on a visible desktop separately.

### Live timeline scrubbing

A native release comparison used silent 12-second, 30 fps clips with a white center fading in from black. During a forward and reverse drag, the test sent pointer moves every 16 ms and sampled the center of the video window 25 times over about 1.2 seconds. The table counts distinct brightness values rounded to hundredths. It measures visible changes during this drag, not playback frame rate.

| Video | Keyframes | Before live updates | Live at `f5d0801` | Adaptive |
| --- | --- | ---: | ---: | ---: |
| 720p H.264 | Only at the start | 1 | 13 | 13 |
| 1080p HEVC | Only at the start | 1 | 17 | 19 |
| 4K HEVC | Every two seconds | 6 | 17 | 21 |

All three pictures reached the last pointer position (16%) when checked after holding still for 350 ms with the button down. Releasing at 61% kept the paused clips there and the playing clip resumed. The first column of counts comes from an earlier run. Counts vary with timing and decoder load.

The playback decoder keeps only the latest pending target. If a seek takes at least 80 ms and the pointer has moved at least eight seconds, the next preview can use a keyframe. Holding still or releasing refines the result with an exact seek. The same drag on a 96-second 1080p AVC clip with ten-second keyframe intervals yielded seven distinct samples at `f5d0801` and nine with adaptive seeking. An eight-second 114 Mbps 4K60 AVC clip yielded four and five. Both held and released frames matched the FFmpeg center brightness within 0.02 on a 0–1 scale after settling. Fast pointer movement can still outrun decoding.

### High-frame-rate 4K seeking

On sources with at least 3,840 pixels on one axis and 50 fps, an exact seek that takes at least 80 ms can trigger keyframe previews while successive targets are at least 120 ms apart. The worker reads the presented time after a rough seek. A mismatch larger than a quarter of the duration, bounded to 2–10 seconds, disables this shortcut for that file selection. Small movements and release still request exact frames.

Three alternating release trials per build compared the eight-second 114 Mbps 4K60 AVC clip against `be095ca`. A run overlapping compilation was discarded after the baseline started playing during the test. The isolated trials first verified pause and then sampled the center brightness 25 times during the same fast forward and reverse drag. Median mean absolute difference between the normalized pointer target and brightness fell from 0.276 to 0.146. Both builds showed a median six distinct levels. The change brought previews closer to the pointer without increasing the number of visible updates. All six held and released positions matched the reference frames. Combined private working set sampled at the end of each drag ranged from 367 to 390 MiB before and 366 to 383 MiB after.

With an eight-second 4K60 AVC fixture containing only one keyframe, the first implementation repeatedly showed the opening image and took about two seconds to reach the held position. With the distance check, the held sample matched at 0.8 seconds in one run. Exact release still took more than half a second. Long intervals between keyframes can require decoding hundreds of frames.

### Timer, skip controls, volume and speed

At 125% scaling, the release viewer displayed the light and dark panels in windows from 360 to 920 DIPs wide. With a three-second interval, **L** advanced from 0:01.033 to 0:04.033 and **J** returned to 0:01.033. Direct entry accepted 1.13× and 1.67×, the wheel raised 1.13× to 1.18× and the panel rejected 4.5×. Frame stepping showed milliseconds with the permanent option off. Scrubbing the three 12-second clips above still reached the held and released targets.

A scripted window sent 400 volume drag moves, reset the slider to 100%, opened and closed the speed panel 80 times and checked fullscreen and a return to a photo. Current GDI objects stayed at 21, combined handles went from 1,205 to 1,208, and combined private working set went from 151.1 to 148.7 MiB across the panel cycles. The player exited on the photo. Closing after amplification saved 100%. These checks used window messages and digitally silent video fixtures.

A silent mpv IPC test interleaved 1,000 equalizer rebuilds with gain changes from 150% to 180%. On this run the player rejected 87 live adjustments during reconfiguration. Replacing the labeled boost filter once recovered all 87. Each check found the equalizer and one boost filter at the new gain with its limiter. The count depends on timing. A separate regression test checks that a delayed failure cannot undo a newer setting, a return to 100% or a file change.

A separate offline test sent the same gain and limiter commands to mpv with PCM file output. For a 48 kHz mono sine wave, the quiet segment peaked at 3,300 sample units with the filter removed, 4,950 at 150% and 6,600 at 200%. A louder segment peaked at 30,000 without the filter and 32,113 at both boosted settings on a signed 16-bit scale. This checks digital gain and peak limiting for that sample. It does not measure perceived loudness, audible artifacts or speaker output. The release playback test also passed 35 consecutive replacements with the new audio settings. Sampled absolute internal offsets after seeking were under 1 ms with AAC and 27 ms after the Opus track switch.

### Playback options and frame capture

An isolated release window saved a position at 6.3 seconds, reopened with 36% volume, unmuted and 1.75× speed on a silent file, and reached 7.47 seconds. Completion cleared the position. Stop, next and folder repeat followed the expected sequence with a photo between movies. Manual navigation still selected the photo.

The mpv test captured the same paused 1280 × 720 source through the copy and save paths. Tests cover PNG transfer, truncated input, pixel conversion, file output and picture geometry. A separate check used colored quadrants and a rotated source, added a quarter turn and switched files to verify reset. A release run drove the native Save video frame dialog on a separate Windows desktop and confirmed a 1280 × 720 PNG. A regression test locks and reads the actual moveable Windows memory block and verifies the DIB header and pixel data. The existing system clipboard was left intact. Publication to it and pasting into another app remain manual checks.

### Chapters, timing and compact playback

A generated 30-second MKV included H.264, silent AAC, embedded SubRip and chapters at 0, 7 and 23 seconds. F7 and F6 moved between the first two starts. A 7–8 second segment still showed the expected position after more than three seconds of playback. A yellow 150% subtitle appeared, and delaying it by 3.25 seconds removed it at the earlier timestamp. F9 switched the information panel to software decoding. At 125% scaling, F8 floated a 600 × 338 pixel player, hid the controls after inactivity and restored the 1000 × 600 original window and pin state on Escape or navigation to a PNG.

The [video integration test](../tools/Test-Video.ps1) explicitly starts software decoding, checks audio and subtitle offsets of +100 ms and −250 ms, checks subtitle scale, observes a 1–2 second loop wrap, then replaces the file and checks that repeat and timing clear. An independent audio test rendered a 10-second 440 Hz sine wave to PCM at 1×, 1.25×, 1.67× and 2×. Durations were 10, 8, 5.988 and 5 seconds. Rising zero crossings in the interior measured 439.7–440 Hz. Speaker quality and physical A/V timing were not measured.

### Time to first video picture

Compared a saved x64 release at `570099c` with the updated release on the same machine. Each build launched three times on an isolated Windows desktop with five 12-second H.264 clips containing silent AAC. Solid colors identified the clips at 640 × 360, 1280 × 720, 1920 × 1080, 854 × 480 and 1280 × 720. Each launch started on the first clip, went to the fifth and returned in order, waiting 300 ms after each player surface was ready.

| Median across three launches and 24 switches per build | Saved build | Earlier start and opening pictures |
| --- | ---: | ---: |
| Launch to first matching center color | 581 ms | 245 ms |
| Launch to ready player surface | 581 ms | 415 ms |
| Next or previous to first matching color | 97 ms | 16 ms |
| Next or previous to ready player surface | 97 ms | 81 ms |
| Sampled peak combined working set per run | 263 MiB | 340 MiB |
| Combined working set after 1.3 seconds on the last clip | 249 MiB | 259 MiB |

The test captured the window with `PrintWindow` and checked the filename and center color. All 24 switches in each build followed the requested order. The new first-picture p95 was 25 ms, down from 128 ms. The temporary picture differed from the playback surface by up to 23 levels per RGB channel on these samples. The final video colors matched the saved build. The release also passed eleven taps and sixteen held steps with two different-sized PNGs between three movies.

The first picture can be static until playback starts. These times include capture overhead and exclude physical display and audible latency. Launches used fresh processes without flushing the Windows file cache. The first updated launch took 455 ms to show a picture. Files with difficult opening frames, saved positions, low memory or unavailable local previews can still wait for playback. Working sets include shared pages across the viewer and its children and exclude dedicated GPU memory. Sampling can miss brief peaks.

### Video startup and player replies

Repeated the same route with the opening-picture build saved as the baseline. First the worker began waiting directly for player replies during startup. Then the window began checking for a completed picture after graphics setup. The first two builds ran three launches and 24 switches each. The final build ran four launches and 32 switches.

| Median | Opening pictures | Direct reply waits | Also check first paint |
| --- | ---: | ---: | ---: |
| Launch to first matching color | 247 ms | 244 ms | 212 ms |
| Launch to ready player surface | 424 ms | 403 ms | 410 ms |
| Next or previous to first matching color | 15 ms | 15 ms | 15 ms |
| Next or previous to ready player surface | 85 ms | 62 ms | 61 ms |
| Sampled peak combined working set | 342 MiB | 333 MiB | 333 MiB |
| Settled combined working set | 260 MiB | 255 MiB | 256 MiB |

The first matching color on switches took 39 ms at p95 before these changes and 40 ms afterward. All switches matched the requested file and color. In six additional paired launches, checking the first paint brought the median first picture from 234 to 205 ms. Player readiness varied from 390 to 397 ms across those two medians. The first launch of the final build took 409 ms to show a picture and 606 ms to reveal the player. These small samples measure window contents and player visibility. They cannot establish a guaranteed latency or the onset of motion or sound.

The final build also passed 53 replacements on one player connection, mixed photo and movie navigation with held keys and reversals, animated image and slideshow checks, music pause and resume, and rapid audio closes. Six camera RAW files matched stock LibRaw pixel for pixel. Both normal and rapid RAW browsing preserved order in both directions.

### Reusing compiled video shaders

The bundled player traced repeated shader compilation during startup with its normal private configuration. Compared a saved release at `bf85bfe` with a build that supplied a shader cache directory. A separate first run populated the cache. Six paired launches per build alternated order on the same five clips above with 300 ms between steps. Each build made 48 switches.

| Median unless specified | Saved build | Reused shaders |
| --- | ---: | ---: |
| Launch to first matching color | 212 ms | 218 ms |
| Launch to ready player surface | 402 ms | 282 ms |
| Next or previous to first matching color | 16 ms | 17 ms |
| Next or previous to ready player surface | 63 ms | 59 ms |
| Switch to ready player surface, p95 | 100 ms | 68 ms |
| Sampled peak combined working set | 331 MiB | 307 MiB |
| Combined working set after 1.3 seconds | 256 MiB | 233 MiB |

A separate launch-only check ran all six orderings of the saved build, an empty shader directory and a populated directory. With the executables already warmed, median player readiness was 400, 394 and 273 ms respectively. The very first launch of the rebuilt executable with an empty cache took 736 ms to reveal the player. The viewer also completed the route when a file blocked creation of the cache directory and left that file unchanged.

The preview timing did not improve. All filenames were in order and the final center colors matched. One early sample differed by one green level. These clips generated 14 shader files totaling 3.1 MiB. Actual cache size depends on the shaders used. New render settings or different hardware may require new shaders.

Three more paired launches with one second between switches measured 398 versus 295 ms to a ready player. On two of 24 switches in each build, the first capture of the newly visible player still had the previous color. The expected color appeared 39–55 ms later. This was a reversal from the fourth to the third clip. Window capture cannot establish what reached the physical display.

Separate trials started playback before viewer graphics setup, forced immediate video output, selected Direct3D 11 explicitly or enabled zero-copy decoding. None consistently improved startup and switching together. Keeping the preview decoder for two seconds instead of 600 ms reduced process launches during one-second pauses, but settled working set rose from 255 to 305 MiB and median switch readiness went from 66 to 67 ms. Those settings stayed unchanged.

### Native window and resources

A separate native run traversed 16 mixed entries in both directions with held keys. It also opened movies individually, switched tracks, stepped, scrubbed, changed speed, looped, replayed and navigated away from a failed selection. At 125% scaling the footer fit a narrow 460-pixel window. The fullscreen surface expanded to 2560 × 1440 after inactivity. A stationary mouse initially retriggered the controls when the child resized. Rechecking pointer coordinates fixed that issue. The audio details now refresh after a decoder reconfiguration even if the property observer only reports the temporary loss of the sample rate.

- A 13-movie forward and reverse route took a median 527 ms across 24 switches at `f5d0801`, starting a process each time. Ten repetitions with reuse took a median 70 ms, 96 ms at p95 and 114 ms maximum across 240 switches with one player. Each step waited 75 ms after the embedded surface became ready. Timings include message pumping in a hidden window and exclude physical scanout.
- On a separate route through nine solid-color HEVC movies, the first window capture after the surface became ready matched the expected center color on all 48 switches, within ten levels per RGB channel of FFmpeg. The median time from key press through capture was 71 ms. A large 4K60 session at 353 MiB private working set started a fresh player on switching to 1080p, which sampled at 114 MiB.
- Reuse trades memory for latency. Sampled combined working sets at `f5d0801` ranged from 182 to 219 MiB during the route. With reuse the combined working set was 204 MiB before switching, 240 MiB after the first round trip and 276 MiB after ten. Combined handles were 1,198 after the first and 1,204 after the last. One second after selecting a PNG, only the viewer remained at 55 MiB and 526 handles. These totals include shared pages and exclude dedicated GPU memory. The optional footer uses combined private working set where available. It showed 110 MiB during paused playback with an independent sample of 21.5 MiB for the viewer and 86.4 MiB for mpv.
- Reducing read-ahead did not consistently lower peaks. On the 4K60 clip, mpv alone used 257 MiB versus 252 MiB at 1.2 seconds and 423 MiB versus 426 MiB after pausing and jumping to 70%. For the 96-second clip those post-seek samples were 212 MiB versus 210 MiB. See [player retirement thresholds](architecture.md#local-video) for the limits applied between files.
- A two-second 720p30 sample used 0.8% of one CPU core in the viewer and 6.2% in mpv. Both rounded to zero while paused. After twelve open, seek and return cycles the viewer went from 63.0 MiB and 529 handles at cycle three to 63.1 MiB and 530 handles at cycle twelve. After another 120 rapid steps, error recovery and five seconds on a still it used 63.2 MiB and 532 handles with no player child. These short runs cannot establish long-term memory behavior.

An eight-minute hidden-window run during development played a 90-minute, 720p30 H.264 file with silent AAC. Ten-second samples showed 12 GDI objects, combined private working set of 97.6 MiB at one minute and 98.2 MiB at eight minutes, and 1,201 combined handles at the end. A second three-minute run with the playback options enabled measured 96.6 and 96.5 MiB at one and three minutes. Both saved the expected elapsed position on close. These runs did not play the entire file.

### Photo regression comparison

A regression check against `be095ca` compared the same 4096 × 3072 JPEG at Fit and actual pixels. Both captures matched byte for byte, with no player launched. The optional release video test also passed 53 consecutive replacements and reported a 62 ms median time to playback restart.

Four alternating trials per build compared the playback changes with `f5d0801` on the same six-JPEG round trip at 65 ms dwell. All 44 positions and dimensions per build matched. Medians across trials were 179.9 → 175.4 ms for first Fit, 1.52 → 1.53 ms for subsequent Fit and 155.8 → 155.9 MiB peak total working set. A 1090 × 695 region of the 4096 × 3072 photo matched byte for byte at Fit and again at actual size. At 4.5 seconds idle, total working set was 128.0 → 127.5 MiB and neither viewer started a video process.

#### Original playback integration

Compared against a saved release of `b38e4cd` with the synchronized flip benchmark, 65 ms dwell and six generated JPEGs from 600 × 900 to 4096 × 3072. Two batches of six alternating trials per build each visited 11 positions forward and back. The first batch briefly overlapped other viewer checks. In the second batch alone, subsequent medians were 1.47 and 1.53 ms respectively. All positions and dimensions matched. Values below are medians across trials. Subsequent frame times include worker wait and Fit submission.

| Metric | Saved release | Video build |
| --- | ---: | ---: |
| First Fit | 179.5 ms | 176.4 ms |
| Subsequent median | 1.47 ms | 1.37 ms |
| Subsequent p95 | 5.91 ms | 5.97 ms |
| Peak total working set | 159.6 MiB | 160.0 MiB |
| Last private working set | 75.9 MiB | 74.9 MiB |

A separate visible 4096 × 3072 JPEG check matched every captured byte in the same 1090 × 695 canvas region at Fit and again at actual size. No player process launched. After 4.5 seconds idle the viewer used 119–127 MiB total working set in two baseline runs and 120–132 MiB with video support. The timings vary between runs and do not establish a speedup. These checks supplement the decoder pixel tests and do not measure physical monitor output.

## 0.1.26 Windows releases

Debug and release each passed 220 standard tests. Verified the profile button’s label, target and tab order, captured About in both themes and ran the live Settings repaint test. The packaged viewer passed 48 ordered navigation steps, feature checks and isolated install and uninstall for 41 extensions.

Checked the release workflow with actionlint. Ran the version, packaging and checksum steps locally and simulated the GitHub CLI calls for a first release, upgrade, duplicate and downgrade. The checks rejected a mismatched tag and corrupt archive. A GitHub-hosted run and publication are still unverified.

## 0.1.25 About and update checks

Debug and release each passed 220 standard tests. In the packaged build, opened About through the menu, read the version, checked GitHub and closed the dialog during a second request. The portable build also passed 48 ordered navigation steps, photo input, feature checks and isolated install and uninstall for 41 extensions.

The hidden dialog test verifies the displayed version, idle state, repeated clicks, completion and a disconnected worker without using the network. Version tests cover numeric ordering, optional lowercase `v`, build metadata, invalid tags, drafts and prereleases. Run `cargo test -p ultrapxl-desktop live_release_check -- --ignored --nocapture` to make a live public request. A missing release is distinct from a successful version match.

At 125% scaling, checked both themes, the live no-release response and simulated results for a newer release, a newer local build, a matching release and errors. The live endpoint had no published version to compare during this check.

## 0.1.24 Settings repaint

Debug and release each passed 217 standard tests and the separate live repaint test. The portable build passed 48 ordered navigation steps, photo input, feature checks and isolated install and uninstall for 41 extensions.

At 125% scaling, captures between input and paint messages in 0.1.23 showed a native checkbox drawn over the switch and the previous palette on child controls during a theme change. After the fix, repeated the captures and exercised 120 rapid mouse and Space key toggles. All five open dropdown captures matched 0.1.23. Windows buffers the Settings dialog during painting. The viewer's photo renderer is unchanged.

Run `cargo test -p ultrapxl-desktop switches_defer_native_drawing_until_custom_paint -- --ignored` on an interactive Windows desktop. This opens an isolated Settings dialog briefly and samples the switch between mouse messages. It leaves saved preferences untouched.

## 0.1.23 Settings dropdowns

Debug and release each passed 217 tests with 10 opt-in tests skipped. The portable build passed the 48-step navigation check, photo input and feature checks, and isolated install and uninstall for 41 extensions.

At 125% scaling, captures of the Action and Key lists reproduced the light scrollbar strip in 0.1.22. Checked all five dropdowns with the new dark palette and the Action list in light mode. Verified the thumb position after page and wheel scrolling and the selected rows after Home and End. A bitmap test covers the thumb and track in both themes at 100%, 125%, 150% and 200%. High-contrast scrollbars stay under Windows control.

## 0.1.22 text and dark theme

Debug and release each passed 216 tests with 10 opt-in tests skipped. The portable build passed 48 ordered navigation steps across three browsing speeds, photo input, Settings, and isolated install and uninstall for 41 extensions.

The 0.1.21 menu capture at 125% scaling reproduced uneven strokes on small letters. With ClearType enabled, the old menu forced grayscale smoothing. The revised capture showed the system subpixel rendering on the same label. A regression test compares the menu font quality to the Windows non-client metrics for that DPI. The Settings test verifies that buttons, selectors and the interval editor retain the dialog font.

The dark canvas changed from `#343434` to `#262626`. Sampled opaque photo regions in the 360 × 300, 700 × 500, 1000 × 720 and 1020 × 744 captures matched 0.1.21 byte for byte. The alpha test checks transparent pixels against the new canvas. Text appearance can vary with the Windows smoothing setting and the display.

## 0.1.21 color accents on neutral surfaces

The theme test checks gray backgrounds separately from the blue accent. At 125% scaling the flip readback checks the empty canvas, the colored title icon and the sky in the welcome illustration in both themes. The app icon extracted from the release executable matched the color icon from 0.1.19. Settings retained the smoothed switches and chevrons.

Compared with 0.1.20, the sampled opaque photo regions matched byte for byte in captures at 360 × 300, 700 × 500, 1000 × 720 and 1020 × 744. The dark canvas changed from `#414141` to `#343434`. The alpha blending test checks partially transparent pixels against the darker background. The extracted portable build passed 48 native navigation steps, the photo and feature checks and the isolated installer test for 41 extensions.

## 0.1.20 neutral controls and canvas

The earlier Settings capture showed stair-stepped switch knobs and cut-off corners. The popup painted a circular background under the native submenu triangle. Checked the revised light and dark dialogs at 125% scaling. The captured Settings and popup surfaces had equal red, green and blue components throughout. Keyboard navigation highlighted a submenu row with a single chevron. Windows composition determines the outer window corners.

An offscreen control test checks for intermediate edge pixels on the switch and chevron at 96, 120, 144 and 192 DPI. A Direct2D readback test checks the entire empty view for neutral pixels at 125% on the flip backend. In a comparison with 0.1.19, the sampled opaque photo regions matched byte for byte at 1000 × 720, 700 × 500 and 360 × 300. A separate test checks alpha blending against the new canvas. Transparent areas naturally show the new background.

Formatting and Clippy passed. Debug and release each passed 215 tests. The extracted package passed the 41-extension installer check, 48 native navigation steps and the feature checks. Opening and closing Settings and F1 twice in the packaged viewer left the same GDI object count after both pairs. Moving the dialog between physical displays and high-contrast themes still need manual verification.

## 0.1.19 RAW browsing and interface

Two release runs per build on the same Ryzen 7 7700 desktop used the same six local camera files, forward then backward with a 65 ms dwell. Reversing build order for the second pair reduced the effect of warm caches. A trial that overlapped packaging and native tests was repeated separately. All 11 positions and dimensions matched on each run. The folder benchmark waits for developed frames and submits Fit and actual-pixel draws. The totals below sum the worker wait column, excluding dwell and rendering.

| Measure | 0.1.18 | 0.1.19 |
| --- | ---: | ---: |
| Total wait for 11 final frames, first pair | 12.07 s | 9.14 s |
| Total wait for 11 final frames, second pair | 11.79 s | 8.94 s |
| X-T2 final frame wait across both runs | 2.73–2.88 s | 1.82–1.91 s |
| Highest total working set, rounded | 772 MiB | 889 MiB |

The mean total fell by about 24%. The higher peak includes the extra working space for eight-thread development. In a separate worker-only test, private resident memory five seconds after returning to the first photo was 117 MiB before and 118 MiB after. That single idle check excludes GPU rendering and cannot predict idle memory for other files or systems.

**Preview delivery.** The [RAW worker check](../CONTRIBUTING.md#raw-browsing-and-reversals) measured first available pixels separately from the final frame. On the initial forward leg, preparing one camera JPEG reduced the D750 wait from about 104 ms to 0.54 ms with the same four-thread developer. Opening the first EOS R still took about 140 ms. On the reverse leg, immediately advancing from a history hit left too little time to prepare the D750, which took about 105 ms. The viewer can still wait on a cold file, a reversal or a missing preview.

With eight threads and a simulated advance 65 ms after a preview, three six-camera round trips per implementation yielded 30 transitions each, excluding initial opens. Allowing a free worker to deliver the prepared preview while a canceled development finished reduced median first-frame delivery from 85.26 to 0.76 ms. The slowest transition still took 131 ms. These measurements include polling and exclude display latency. The two rapid routes covered 32 positions across 17 files. The Sigma fp DNG opened directly without an embedded JPEG. All 17 developed frames matched stock LibRaw pixel for pixel.

**Interface checks.** Reviewed light and dark UI captures, the empty view, the information panel, a 360 × 300 window, Settings, submenus and keyboard help. Tests cover menu labels and mnemonics, keyboard traversal, shortcut conflicts, invalid intervals, hover visibility and the information scrollbar. Check high contrast and moving between monitors with different DPI on a physical desktop.

**Release checks.** Formatting and Clippy passed. Debug and release each passed 212 tests. Separate runs exercised 11,000 mixed worker transitions and a 100,001-path gallery. The extracted package passed isolated installation and removal for 41 extensions, 48 ordered native steps, the photo and feature checks and ten RAW steps with a reversal in each preview mode.

## 0.1.18 caption and hover regression checks

An isolated Windows test reproduced the inactive maximize square in 0.1.17. The title bar returned `HTMAXBUTTON`, but releasing over the square left the window at its original size. In 0.1.18 the same input maximized the window, a second click restored it, and releasing outside canceled the press. Both client and non-client releases were exercised. Window hit tests cover the resize border and 100% and 200% DPI. Check the Windows 11 Snap flyout separately on a visible desktop.

The GPU readback test samples the two arrow locations before hover, while targeting each one, and after moving to the middle. The opposite edge stays clear. The layout test also checks keyboard focus in windowed and fullscreen modes.

## 0.1.17 photo controls and resource monitoring

The desktop tests check photo controls from 360 to 2560 DIPs wide. They cover the side arrows with and without panels, an idle canvas, unavailable directions, keyboard focus, metadata, and the RAM toggle. GPU readback was inspected at 1000 × 720, 700 × 500 and 360 × 300 with local photos. The [native test](../tools/Test-UltraPXL.ps1) with `-Features` clicks the arrows before and after toggling the strip. The extracted package also passed these checks and the isolated installer test for 41 extensions.

Six hidden-window runs per build compared the previous local build with the thumbnail and input fixes against the new layout. Both had the strip enabled and RAM reporting off. Each run used the same nine mixed-size JPEGs, 16 held-key steps with a reversal and 150 ms pacing. The first three pairs ran the old build first and the rest reversed the order. All selections arrived in order.

| Measure | Before layout change | 0.1.17 |
| --- | ---: | ---: |
| Median elapsed time for 16 steps | 2556.5 ms | 2598.5 ms |
| Initial settled private commit | 169.7–172.5 MiB | 170.5–172.3 MiB |
| Peak working set | 375.0–403.6 MiB | 388.2–418.5 MiB |

The median route was 42 ms longer. The time includes pacing, hidden-window message handling and decoding. It does not isolate drawing cost or measure visible frame latency. Peak memory includes concurrent decoded frames and varies between runs.

The [endurance harness](../CONTRIBUTING.md#optional-endurance-run) sampled every five seconds for 65 seconds of browsing with the strip and memory readout enabled, followed by five seconds at rest. Over 787 selections, current GDI objects stayed at 12 and the process peak reached 14. The final working set was 59.11 MiB. System paged pool went from 601.48 to 601.00 MiB and nonpaged pool from 1010.10 to 1008.09 MiB. These are machine-wide pool allocations. Run the longer test to look for gradual growth.

## Thumbnail and input regression checks

With memory load above 85%, the old worker left all eight neighbors empty. At the ordinary 64 MiB decode ceiling, three of those JPEGs also exceeded the full-frame limit. A release run with native JPEG reduction filled all nine slots in 253 ms after requesting the strip. This measures worker replies, excluding the first photo's load and screen presentation. Oversized or inaccessible files can still show a clickable placeholder.

To repeat the check, set `ULTRAPXL_STRIP_DIR` to a local folder with at least nine JPEGs. Include a neighbor whose full BGRA size exceeds 64 MiB. The test uses the first nine filenames in lexical order.

```powershell
cargo test --release --locked -p ultrapxl-desktop jpeg_strip -- --ignored --nocapture
```

Two hidden-window runs per build used the same nine images, the strip enabled, and 16 held-key steps forward and back at the 150 ms setting. Both builds visited every file in order. Initial private commit after settling was 138.9–139.6 MiB before and 139.3–139.8 MiB after. Peak working set varied from 306.9–326.5 MiB before and 305.1–341.3 MiB after. These samples include full photo decodes. They do not establish a speed or memory improvement.

The native `-Features` test checks that Right pans a zoomed image, double-click restores browsing without entering fullscreen, and mouse Back and Forward select the expected files. The viewport test checks recentering and preservation of rotation. For a visible check, zoom off-center, rotate, pan and double-click in both windowed and fullscreen modes. Confirm the photo stays rotated, returns to Fit and follows window resizes.

## 0.1.1 memory and navigation regression check

Both release builds started at the first file of the same 16-JPEG folder made from Windows wallpapers. Run the slideshow to the end, leave the window open, and sample the dedicated process using the Windows `WorkingSetPrivate` performance counter. Report values in MiB (bytes divided by 1,048,576). This compares resident private pages after browsing. It does not measure the peak, graphics memory or total allocations.

| State | 0.1.0 | 0.1.1 |
| --- | ---: | ---: |
| Settled on photo 16 | 479.3 MiB | 95.2 MiB |
| Back on photo 15 with the previous neighbor ready | — | 130.4 MiB |
| Same photo after the four-second timeout | — | 95.2 MiB |

This is one local comparison. File dimensions, decoder scratch space, and graphics drivers affect the results. A 3840 × 2400 BGRA frame alone takes about 35.2 MiB.

The [viewer tests](../crates/ultrapxl-desktop/src/viewer/tests.rs) exercise actual workers and simulated draw completions. They inject repeats during decode, between completion and presentation, and after presentation in both directions. Separate cases preserve a sequence of early right and left taps, clear queued taps on a new open, and advance after a failed frame. For a manual check, hold Right in a folder of numbered images, watch the image content and position, and release. The selected image can finish loading. No backlog of auto-repeats should keep moving the selection.

## Image browsing performance

### HEIC and AVIF stills

Release decoder probes opened ten local HEIC, HEIF and AVIF photos including two 4K HDR images in the same order on a 16-logical-processor machine. Two passes alternated build order against the release at `254c4c4`. The totals below exclude pixel checks and rendering. Full-resolution pixel and dimension hashes matched. Native viewer runs held the right arrow through the folder and reversed to the start. All 19 positions appeared in order on the saved build and in each new mode.

| Setting | Ten decodes, mean | Native peak working set | After 5 s |
| --- | ---: | ---: | ---: |
| Saved, two threads | 1,326 ms | 248 MiB | 144 MiB |
| Balanced, up to four | 892 ms | 265 MiB | 146 MiB |
| Performance, up to eight | 744 ms | 265 MiB | 133 MiB |

Efficient retains the two-thread ceiling. The memory columns are single native runs. In an earlier comparison on the same folder, two 65 ms round trips per configuration averaged 4.88, 5.74 and 6.73 seconds of total process CPU time respectively. The extra parallelism can cost CPU time even as waits shrink. Tiled files benefited most. A separate HEIC took 218, 214 and 214 ms. The [limits](architecture.md#decoding-engine) apply per image and leave other formats and animation thread limits unchanged.

### RGBA conversion

Two paired release comparisons against `fedbacf` each included two launches per build. Each launch checked one cycle and timed four more for eight animations and two still WebPs. Hashes of all 187 animation frames, their delays and loop counts and both still images matched. The conversion test covers all 65,536 combinations of channel and alpha and partial vector tails.

On an AVX2 machine the median time per frame for a 640 × 360 RGBA APNG fell from 0.51–0.52 to 0.25–0.26 ms. An animated 720p WebP with the alpha flag fell from 9.37–9.73 to 8.28–8.80 ms. A still WebP with alpha fell from 6.24–6.28 to 5.38–5.42 ms. RGB-only APNG and WebP timings showed no consistent gain. These times exclude painting and encoded delays. One updated run peaked at 32 MiB and held 18 MiB after 300 ms. Other runs on both builds peaked at 21–24 MiB and held 8–9 MiB.

### Selective RGB PNG streaming

Compared release decoder probes with `7f42c7c` on seven PNGs in the same order, alternating builds across two runs each. Each launch verified the first pass and timed three more. All pixel hashes matched. The four newly eligible 8-bit RGB images ranged from 1280 × 720 to 3840 × 2160. Their median decode times fell from 5.58–44.08 ms to 3.36–28.48 ms. The highly compressed 16384 × 520 grid stayed on WIC at about 15 ms. The other two images kept their previous paths. Peak working set was 42–43 MiB. At 300 ms the updated process held 9.5 and 19.6 MiB. One saved run held 9.5 MiB and the other idle sample was unavailable. These are short decoder measurements. The density threshold is a heuristic and does not guarantee a speedup for every file.

A combined comparison with `254c4c4` checked ten HEIF-family stills, seven PNGs, two still WebPs and eight animations. All 206 image and frame hashes matched, including animation delays and loop counts.

## RAW browsing modes

### RAW disk cache and GPU experiments

The [release worker test](../CONTRIBUTING.md#raw-browsing-and-reversals) opened the same 11 local RAWs as the adaptive comparison below, then reversed to the first. Performance mode and camera previews were enabled. Each process started fresh with no intentional pause between full results. Timings end when the viewer accepts the developed pixels. They exclude painting, display refresh and instrumentation between selections. The Windows file cache was warm.

| Performance mode | First full image | Ten forward | Ten backward | Peak working set | Private after 5 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Saved release before disk caching | 542 ms | 4,335 ms | 5.95 ms | 676 MiB | 394 MiB |
| Empty disk cache, writing entries | 598 ms | 4,506 ms | 5.88 ms | 676 MiB | 395 MiB |
| Populated disk cache, median of three launches | 11.7 ms | 20.1 ms | 6.55 ms | 403 MiB | 393 MiB |

The first two rows are single runs. During an earlier trial the camera JPEG could hold up an in-progress cache read. Deferring a cold JPEG until a cache miss cut the median wait for the Samsung SRW from 185 to 15 ms and the median forward total from 190 to 20 ms. A prepared JPEG can still appear immediately. Held arrows in the native viewer reached all 21 expected positions in order, including the reversal.

The 11 complete entries used 392 MiB and matched independently developed BGRA pixels byte for byte. The initial camera JPEG on the saved build arrived in 3.9 ms. A cache hit can take longer to show its first pixels while delivering full detail much earlier. First visits, changed files and entries evicted from the 2 GiB cache still require development. A busy worker can skip a save. The [setting](interface.md#intended-state-transitions) defaults to off because it writes unencrypted copies of full-resolution display pixels.

A separate Direct3D 11 compute experiment moved Bayer AHD demosaicing to the GPU. LibRaw still unpacked the sensor and performed the remaining color and output processing. Across three runs the median total for all 11 files fell from 4.88 to 3.31 seconds with whole-frame transfers. Device startup made the first file slower. Starting initialization during unpacking and processing 512 rows at a time brought the median from 4.82 to 2.88 seconds, including transfers. The first file fell from 510 to 340 ms. For the 6496 × 4336 sensor, the three temporary buffers for one band totaled about 79 MiB versus 645 MiB for the entire frame. Actual GPU memory use depends on the driver and was not measured.

An isolated build ran the shader through the viewer workers with disk caching disabled. Ranges cover two runs each, except for buffer reuse with three runs. The measurements include transfers and per-process GPU setup. Each return traversal took 4.9–6.4 ms in total.

| Worker experiment | First full image | Ten forward | Peak working set | Private after 5 s |
| --- | ---: | ---: | ---: | ---: |
| CPU control | 530–566 ms | 4.26–4.35 s | 676–691 MiB | 394–395 MiB |
| GPU, separate buffers per band | 371–378 ms | 2.64–2.72 s | 1,090 MiB | 682–687 MiB |
| GPU, reuse buffers | 368–377 ms | 2.71–2.86 s | 1,080–1,127 MiB | 702–715 MiB |
| GPU, release buffers and trim after each photo | 411–464 ms | 2.88–2.91 s | 756–772 MiB | 438–450 MiB |

Reusing buffers alone gave no consistent improvement. Explicitly releasing them and asking the graphics driver to trim unused allocations recovered most of the extra working set at a cost of about 0.2 seconds over the ten forward switches.

The shader reproduced every RGB byte for the 11 files and four additional Bayer samples on the test machine. Two other samples used LibRaw's CPU path. The first prototype used a standalone implementation. The [GPU RAW beta](formats.md#camera-raw) now runs inside the optional parallel LibRaw runtime and retains the normal interpolation choice.

#### Integrated GPU RAW beta

The same route ran again with about 26 GiB of available memory and 12 GiB of commit headroom. Each launch used a fresh process and a warm Windows file cache. The first row shows ranges over two runs of the saved disk-cache release with its cache off. The GPU row shows medians over three runs. The remaining rows are individual runs. As above, waits measure delivery to the viewer, excluding rendering.

| Build and setting | First full image | Ten forward | Ten backward | Peak working set | Private after 5 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Saved CPU | 427–439 ms | 3.61–3.74 s | 5.43–6.01 ms | 676 MiB | 394–395 MiB |
| New build, GPU and cache off | 442 ms | 3.75 s | 5.54 ms | 676 MiB | 395 MiB |
| GPU, cache off | 313 ms | 2.13 s | 4.94 ms | 748 MiB | 432 MiB |
| GPU, empty cache | 315 ms | 2.22 s | 6.24 ms | 743 MiB | 431 MiB |
| GPU enabled, populated cache | 8.97 ms | 11.53 ms | 5.55 ms | 403 MiB | 393 MiB |

The GPU forward total varied from 2.03 to 2.21 seconds. The first two GPU completions of the initial ARW took 309 and 313 ms. On the other launch the CPU handled that file while the device initialized, taking 464 ms. The camera JPEG arrived in about 3 ms on all three launches. In a separate run with a 600 ms pause after each full image, all ten forward results were ready and their waits totaled 5.38 ms. Preview-driven navigation can still cancel unfinished work. Held arrows and immediate reversal kept all 21 positions in order both with and without a populated cache.

The final [corpus test](../CONTRIBUTING.md#optional-camera-corpus) compared all 17 full-resolution outputs to stock LibRaw. All bytes matched. The 11-file route and four other Bayer samples used Direct3D 11. The X-Trans and monochrome samples used CPU processing. These results cover one machine and graphics driver.

A separate fault-injection build threw a simulated device error after the first 512 rows of the fifth file. Four earlier files completed on the GPU. The interrupted Nikon NEF was reopened on the CPU and subsequent requests stayed on the CPU. All eleven results matched stock LibRaw. A run using the earlier CPU-only DLL also completed all 21 positions. This checks recovery from a reported graphics error. Physical device removal and other vendors' drivers remain untested.

#### RAW processing and scheduling trials

The same [release worker route](../CONTRIBUTING.md#raw-browsing-and-reversals) compared the integrated GPU beta above with a new parallel DLL. Both used Performance mode with camera previews on and disk caching off. Each process opened the ARW, moved through the next ten photos as soon as each full result arrived and reversed to the first. The Windows file cache was warm. Process CPU time sums work across cores and includes the five-second idle check. The waits exclude painting and display refresh.

| Full development | First full image | Ten forward | Ten backward | Process CPU | Peak working set | Private after 5 s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Saved GPU | 291 ms | 2.09 s | 5.12 ms | 12.08 s | 754 MiB | 432 MiB |
| Updated GPU | 250 ms | 1.43 s | 5.42 ms | 8.50 s | 754 MiB | 432 MiB |
| Saved CPU | 404 ms | 3.33 s | 5.27 ms | 23.09 s | 676 MiB | 395 MiB |
| Updated CPU | 351 ms | 2.50 s | 5.71 ms | 19.84 s | 677 MiB | 396 MiB |

The GPU rows are medians of three saved and five updated runs. Each CPU row is a single run. The opening JPEG still took about 3 ms. Four updated launches developed the first ARW on the GPU in 228–261 ms. One fell back to the CPU and took 426 ms. A faster sequence of full results can leave less time to prepare a preview. In the no-pause GPU runs the Samsung preview median rose from 57 to 88 ms while its full-resolution wait fell from 669 to 515 ms. Total first-pixel waits across the 20 switches rose from 81 to 148 ms.

A separate rapid test moved on 65 ms after a preview appeared. Across three runs per build the median total first-pixel wait for 20 switches fell from 149 to 120 ms. The median reported peak working set rose from 260 to 280 MiB, with one updated run reaching 357 MiB. Median private memory after five seconds held at 178 MiB. Held arrows in the native viewer visited all 21 positions in order. The [corpus check](../CONTRIBUTING.md#optional-camera-corpus) matched stock LibRaw byte for byte and reproduced each result on a second decode on all 17 files with GPU RAW both on and off. Fifteen files used the GPU when enabled. Results cover one machine and driver.

The [parallel build](../CONTRIBUTING.md) splits sensor scaling, RGB conversion and output across workers. Measured separately on the same 11 images after GPU setup, these changes reduced processing time from 2.75–2.82 s to 2.38–2.45 s, 2.46–2.48 s and 2.66–2.69 s respectively. Using eight workers for all three passes raised total process CPU time from 12.08 to 14.81 seconds on the GPU route. Capping the entire decoder at four slowed the first CPU-only open from 404 to 445 ms. Only the three new passes have a four-thread ceiling.

The first large ARW sometimes reached interpolation just before GPU setup finished. With the faster passes alone all eight fresh launches of the isolated decoder used the CPU for that photo. Allowing up to 50 ms for initialization gave eight GPU completions and cut median development from 354 to 233 ms. A slow device can still cost the full wait before CPU fallback. Starting setup earlier at file selection had no measurable advantage in a separate test.

The following prototypes stayed out of the release.

- Folding color conversion into the GPU shader took 1.847 s forward versus 1.854 s with CPU color parallelism alone. The difference was small and the shader assumed a specific processing order and output profile.
- Overlapping GPU readback with the next band took 2.50–2.60 s in isolation against 2.55 s for the control. The extra buffer raised the worker peak by about 35 MiB.
- Starting the nearest development before a second preview finished gave no consistent full-frame gain. Running two developments together reduced forward waits from about 2.16 to 1.53–1.56 s. In a separate rapid test, waits for the first pixels across 20 switches rose from 134 ms to 215 ms with earlier work and 547 ms with two developments. Peak working set rose from 251 to 292 and 363 MiB respectively.
- In memory, XPRESS reduced 392 MiB of cached pixels to 325 MiB and XPRESS Huffman to 246 MiB. Decompression across the set added 386 ms and 1.15 s respectively. Omitting opaque alpha reduced the size to 294 MiB but restoring it took 65 ms. All bytes matched after reconstruction. These timings exclude disk I/O. Slower storage could change the balance.
- A specialized Samsung bit reader cut one SRW decode from 665–689 to 632 ms in isolation. Combined with the CPU changes it saved about 10 ms across the set. One camera sample gave too little coverage to justify a second unpacker.

### Adaptive RAW development and lookahead

This comparison uses the saved release of the two-file Performance mode with its original 4 GiB headroom requirement. The route used 11 local files in ARW, CR2, CR3, DNG, NEF, NRW, ORF, PEF, RAF, RW2 and SRW order, then reversed to the ARW. Ten had camera JPEGs. The Sigma fp DNG had none. At the start of the baseline run, Windows reported about 20 GiB of free physical RAM and 3.1 GiB of commit headroom. The earlier build therefore developed every new selection on demand using stock LibRaw.

The [worker test](../CONTRIBUTING.md#raw-browsing-and-reversals) reports time until the viewer accepts full-resolution pixels. Pauses, drawing and monitor refresh are excluded. Each row covers one round trip. For the final runs a temporary test process reserved unused commit space to bring the starting headroom back to 3.1 GiB without changing Windows settings. Peak is process working set. Idle is private working set after five seconds.

| Performance mode | Pause after full image | First open | Ten forward | Ten backward | Peak | Idle |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Saved | 600 ms | 1.16 s | 10.24 s | 1.16 s | 636 MiB | 286 MiB |
| Adaptive | 600 ms | 0.53 s | 5.55 ms | 5.47 ms | 649 MiB | 394 MiB |
| Saved | None | 1.15 s | 10.57 s | 1.18 s | 651 MiB | 286 MiB |
| Adaptive | None | 0.53 s | 4.41 s | 6.08 ms | 676 MiB | 394 MiB |

At 600 ms, every forward step reused a completed development. Without a pause the largest individual forward wait was 1.19 s for the Samsung SRW. A repeat with 4.1 GiB of starting headroom and camera previews disabled delivered all ten forward developments in 5.68 ms total at the 600 ms pace. In a separate 65 ms preview-driven run the total first-pixel wait across 20 steps changed only slightly, from 313 to 299 ms. The new build spent 187 ms on the first encounter with the previewless DNG. Rapid movement can still interrupt development before a file enters history.

All 11 files matched stock LibRaw pixel for pixel. The native viewer kept all 21 positions in order with both taps and held arrows. In a 700 ms tap run its sampled working set peaked at 722 MiB and fell to 517, 195 and 164 MiB after 5, 14 and 32 seconds idle.

A series of single-variable release experiments used the same route and a 600 ms pause after each completed image. Totals below cover ten forward switches and exclude the first open. Each prototype represents one measurement. The final build sizes its thread team and reserves memory using the identified sensor.

| Prototype | Total wait for full detail | What changed |
| --- | ---: | --- |
| Saved build | 10,240 ms | The old memory gate disabled preloading and parallelism |
| Four threads | 5,371 ms | Allow parallelism under the measured commit limit |
| Four threads and two ahead | 450 ms | Admit full developments using a size estimate |
| Eight threads and two ahead | 338 ms | Raise the team ceiling when resources permit |
| Four threads and two ahead with longer history | 518 ms | Keep all ten return images ready |
| Same history and four ahead | 6 ms | Start the largest file earlier |
| Same history and the whole folder ahead | 6 ms | No further improvement on this route |

With four threads and two ahead, starting work alongside the selected decode increased first-open time from 659 to 766 ms. Running two background developments together reduced forward waits from 4.90 to 3.92 s with no pause after each full image, but first-pixel waits grew from 95 to 1,696 ms. A single background development leaves a worker available for camera previews.

Separate experiments used the same 11 files. LibRaw interpolation settings 0 and 2 both changed the developed byte hash on every image. An experimental Direct3D compute shader produced the same BGRA bytes as a CPU reference. Across all files the CPU conversion took 118 ms and GPU conversion including transfers took 203 ms on the first pass and 93 ms on the third. These figures cover final pixel packing only. See the [separate demosaicing experiment](#raw-disk-cache-and-gpu-experiments) above.

Uncompressed developed pixels occupied 392 MiB. A temporary file experiment verified identical data after unbuffered reads in 2.5–20.4 ms per file. The [optional disk cache](#raw-disk-cache-and-gpu-experiments) adds revision checks, checksums and eviction to this approach.

### Earlier two-file comparison

The [release worker test](../CONTRIBUTING.md#raw-browsing-and-reversals) visited Canon CR3, Fujifilm RAF, Leica DNG, Nikon NEF, Panasonic RW2 and Sony ARW in that order, then returned through every file. The table covers ten switches in one run per mode with a 600 ms pause after each full image. Waits exclude the initial open, pauses, drawing and monitor refresh. Peak working set includes opening. Idle memory is private working set five seconds after the final return.

| Mode | Total wait for full detail | Full results under 1 ms | Peak | Idle |
| --- | ---: | ---: | ---: | ---: |
| Efficient | 11.45 s | 1 of 10 | 750 MiB | 118 MiB |
| Balanced | 8.21 s | 3 of 10 | 746 MiB | 211 MiB |
| Performance | 2.82 s | 7 of 10 | 794 MiB | 487 MiB |

All five backward steps in Performance reused full images in 0.51–0.59 ms each. First pixels were already fast with camera previews in all three modes. The largest remaining wait in Performance was 2.26 s for the Fujifilm file while development was in progress. The initial Canon took 186 ms for the preview and 1.38 s for full detail. CPU load, available memory and browsing speed affect how much work can finish in advance. A repeat Performance run delivered eight of ten full frames in under 1 ms.

Three paired runs against the saved `804e3d9` release advanced 65 ms after each camera preview. Both builds kept all 11 positions in order. The median total wait for first pixels over ten switches fell from 252 to 40 ms with Performance. Rapid browsing can still outrun sensor development. The median wait for full detail on the last file rose from 3.27 to 3.38 s, with individual waits across both builds ranging from 1.23 to 3.48 s.

In a separate Windows run from Leica through Sony and back, Performance reached 1,059 MiB of sampled working set including graphics and decoder allocations. After 5, 14 and 32 seconds idle it used 591, 291 and 198 MiB respectively. The decoded pixel budget is only part of the process total.

All six developments matched stock LibRaw pixel for pixel. A second route through Panasonic, Sigma fp DNG without a camera JPEG and Sony checked full preloading with camera previews both enabled and disabled. After 1.1 seconds on the previous image, the first move to the Sigma delivered full detail in 0.60 and 0.57 ms respectively.

Separate LibRaw experiments compared three paired runs per camera. Moving from eight to sixteen decoder threads changed the sum of the six median times from 4.98 to 5.00 s. A half-size sensor pass reusing the unpacked data delivered a smaller image in 72–352 ms on five cameras but delayed full detail by 72–164 ms. The monochrome Leica still returned full dimensions. Neither experiment changed the production decoder.

## RAW preview handoff and animation decoding

Compared with the release saved at `15e6769`. The [RAW route test](../CONTRIBUTING.md#raw-browsing-and-reversals) advanced 65 ms after each preview on a six-camera round trip. Three paired runs covered 30 transitions per build in order. The first direction change returned from the Sony ARW to the Panasonic RW2. The saved build spent 7.2, 79.3 and 107.2 ms waiting for first pixels there. A free worker starting the requested preview during cancellation reduced those waits to 6.6–7.0 ms. The median sum of waits across ten transitions fell from 307 to 167 ms. These are worker delivery times and exclude display latency. Other transitions varied, particularly when a large preview was still decoding.

Peak working set on the rapid route was 421–422 MiB and idle private memory was 117–118 MiB across both builds. Temporary JPEG work can overlap an unfinished RAW cancellation. The helper requires the existing camera preview budget and does not add a prediction, cache entry or thread. A cold initial open still has to extract and decode the embedded JPEG. Files without one still need full development.

A separate half-resolution decode experiment with the Canon and Nikon camera JPEGs produced identical BGRA bytes using the project's other JPEG decoder. Its scaled decode did not expose the cancellation check used by the viewer. The production path retains cancellable decoding and the existing preview resolution.

Both normal and rapid RAW checks kept all 11 positions in the final build. Full development matched stock LibRaw pixel for pixel on all six files.

For animation, two sets of six paired runs alternated the saved and updated release decoders. Each run checked one cycle, then timed five cycles including opening the file. The second set added a 720p RGB WebP. Ordered hashes of pixels, dimensions, delays and play counts matched for 187 frames across eight files.

| Median decode time per frame | Saved | Updated |
| --- | ---: | ---: |
| Non-interlaced RGBA APNG, 640 × 360 | 0.641 ms | 0.588 ms |
| Non-interlaced RGB APNG, 1280 × 720 | 3.835 ms | 3.484 ms |
| Interlaced APNG, 47 × 39 | 0.048 ms | 0.048 ms |
| Opaque lossless WebP, 640 × 360 | 0.348 ms | 0.302 ms |
| Opaque lossy WebP, 1280 × 720 | 8.982 ms | 8.601 ms |
| Lossy WebP with the alpha flag, 1280 × 720 | 10.688 ms | 10.673 ms |
| GIF, 640 × 360 | 0.657 ms | 0.631 ms |
| GIF, 1280 × 720 | 2.953 ms | 2.900 ms |

These figures exclude drawing and encoded delays. Small differences varied between runs. Interlaced APNG and WebP with alpha showed no consistent gain. The 720p non-interlaced APNG scratch buffer shrank from 3,686,400 to 5,120 bytes. Median sampled peak working set for the decoder process was 18.4 MiB before and 18.0 MiB after. The native viewer paused near 82–83 MiB on that APNG and 88–89 MiB on the alpha-flagged WebP on repeat launches. One first run of the updated APNG viewer reached 105 MiB and paused at 98 MiB.

Four 65 ms round trips per build through the 11-file mixed still gallery preserved all 80 transitions. Median waits including Fit drawing were 2.03 ms before and 1.98 ms after. Median peak working set in benchmark mode rose from 171.1 to 176.5 MiB. Both builds topped out at 63.3 MiB of cached plus reserved pixels and ended with 3.5 MiB. Two native window round trips per build at 130 ms per step visited all files in order. The saved viewer peaked at 182.6–187.7 MiB and settled at 113.5–118.6 MiB after five seconds. The updated viewer peaked at 182.3–182.5 MiB and settled at 113.2–113.3 MiB. The benchmark peak increase did not repeat in those native runs.

## Animation and photo checks against `7c6bbba`

Three paired release runs decoded five cycles per animation after one verification cycle. Each sample measures the time to open and decode one cycle divided by its frame count. The comparison excludes playback delays and drawing.

| Median decode time per frame | Saved build | GIF compositor update |
| --- | ---: | ---: |
| GIF without transparency, 640 × 360, 48 frames | 0.865 ms | 0.598 ms |
| GIF with transparent updates, 1280 × 720, 12 frames | 4.644 ms | 2.727 ms |

The ordered hashes of dimensions, pixels, delays and loop counts matched across 168 frames in two GIFs, two APNGs and one animated WebP. The APNG and WebP timings varied by about 2% or less. Median sampled decoder peak working set was about 16 MiB on both builds. The native viewer used 93–95 MiB paused on the larger GIF. Still-image opening and encoded playback speed are unchanged.

Three round trips per build through 11 mixed-size JPEG, PNG, WebP and TIFF files at 65 ms per step preserved all 60 selections. Median image wait was 0.199 ms before and 0.209 ms after. Including Fit drawing it was 1.75 and 1.81 ms. Median peak working set was 171.2 and 171.7 MiB. Held-key checks passed at 65, 100 and 150 ms. The still-image path was unchanged.

Normal and rapid round trips through six camera RAWs preserved all 11 positions per trip. Developed pixels matched stock LibRaw on all six files. Ready previews usually arrived in under 1 ms, while misses could take tens of milliseconds and full development took roughly 0.4–2.3 seconds on the normal route. Peak working set on that route was about 751 MiB on both builds and idle private memory was 117–118 MiB. Preload limits and full-resolution processing remain unchanged.

## Benchmark example

After a [release build](../CONTRIBUTING.md#build-on-windows), run this command in PowerShell from the repository root. The following round trip uses the five bundled images. Expect nine rows. Choose a fresh filename for each run.

```powershell
$run = Start-Process -Wait -PassThru -WindowStyle Hidden -FilePath .\target\release\UltraPXL.exe -ArgumentList '--benchmark "crates\ultrapxl-image\tests\fixtures" "target\smoke.csv" 65 roundtrip'
if ($run.ExitCode -ne 0) { throw 'Benchmark failed. Check the input and use a new CSV filename.' }
Import-Csv .\target\smoke.csv | Format-Table position, width, height, codec, source
```

## Benchmark mode

The [benchmark command](#benchmark-example) uses the normal gallery, background workers, image decoder, viewport, and Direct2D renderer with a hidden 1440 × 940 window at 96 DPI. It does not use your window settings, touch the clipboard, change the images, or send results anywhere. Pass a local test folder or one file and a **new** CSV path. The program exits with a nonzero code on error. Discard partial reports from failed runs.

| Measurement | Interpretation |
| --- | --- |
| `wait_us` | Open or Next through the worker result. Includes scheduling and any outstanding folder discovery. Since 0.1.4 the first wait also includes overlapping render-target setup. The initial folder search to find the first image is outside this timer. |
| `fit_draw_us` | CPU time to submit the Fit draw including the upload. Through 0.1.3 the first draw included target creation. Add this to `wait_us` for time to Fit submission. |
| `actual_draw_us` | CPU time to submit a 100% draw using the resident bitmap. This excludes physical scanout and compositor latency. |
| `private_ws_bytes` | Resident private pages at the sample, where available. |
| `private_commit_bytes` | Private committed memory. Some pages may be nonresident. |
| `peak_total_ws_bytes` | Process high-water mark including shared pages since launch. This is a different metric from private working set. Dedicated GPU usage requires separate tracing. |

### Reading the benchmark profile

The default benchmark keeps the original CSV columns first. All time columns ending in `_us` are microseconds. Only explicit benchmark runs write a report.

| Additional field | Interpretation |
| --- | --- |
| `codec` | Added in 0.1.6. The original successful decoder (for example `jpeg`, `png`, `webp` or `wic`) follows the image through preloading and history. |
| `source` | `ready` for a decoded neighbor, `in_flight` for a promoted prediction, `history` for a retained previous frame, `demand` for a fresh decode including stale cache fallback. |
| `lookup_us`, `revision_us` | Selection lookup inside the scheduler and the worker's validation of the selected file's metadata. |
| `decode_us` | Original file decode including reading, conversion, orientation and output allocation. Can overlap earlier frames. Never add it to navigation wait. |
| `stored_frame_bytes`, `bgra_frame_bytes` | Added in 0.1.15. Pixel bytes held in the selected CPU frame and its equivalent at four bytes per pixel. Both exclude codec scratch space, GPU resources and any outgoing photo. |
| `cached_bytes`, `reserved_bytes` | Ready speculative pixels including history and outstanding speculative output reservations sampled when writing each row. Excludes selected pixels, retired allocations and graphics resources. |
| `startup_target_us`, `first_fit_us` | First render target setup inside the initial wait, and benchmark entry through first Fit submission respectively. Neither is full process launch time. |
| `fit_target_us`, `fit_upload`, `fit_upload_us` | Per-draw target check, upload path (create, reuse, tiles or none) and texture update time. |
| `fit_record_us`, `fit_end_draw_us` | Draw command recording including UI, and time inside Direct2D EndDraw. The latter can include presentation waits. Both are part of `fit_draw_us`. |
| `presentation` | Default synchronized presentation or an immediate diagnostic run. |
| `backend`, `fit_present_us` | Added in 0.1.5. For `flip`, the separate DXGI Present duration is included in `fit_draw_us`. For `hwnd`, presentation occurs inside EndDraw and the separate column is zero. |

Append `--fit-only` to skip the extra draw at actual pixels. Its timing column will be empty. The default benchmark changes the viewport directly for this draw, without issuing a user inspection command that would trim the cache. Append `--immediate` only for a diagnostic comparison. This uses the [Direct2D immediate presentation option](https://learn.microsoft.com/en-us/windows/win32/api/d2d1/ne-d2d1-d2d1_present_options) in the hidden benchmark. Removing a refresh wait can dramatically lower the CPU time in EndDraw. That cannot establish a visible improvement or rule out tearing. The normal viewer always uses synchronized presentation. The immediate diagnostic forces the window target, so comparing it with a flip run changes two variables.

**Single image.** Draw at Fit and 100%, return to Fit, then sample after 0.5, 5, 10 and 30 seconds. Later rows repeat the first frame timings. The app may preload a neighbor, as in normal use.

**Folder.** The default is one forward pass in natural order with 100 ms from each frame becoming ready to the next request, including drawing time. Both renderers therefore have the same nominal window to preload, even if one submits draws faster. When drawing takes longer, the next request starts immediately afterward. Expect one row per file. Exclude the initial open when comparing navigation times.

**Custom routes in 0.1.3.** Add an optional nonnegative whole number of milliseconds after the CSV filename to override the dwell. Add `roundtrip` to turn around after the last image, visiting N images in 2N − 1 draws. The benchmark verifies each index and the folder count. A zero dwell still draws each frame before requesting the next. These are discrete navigation requests, independent of the held-key timer and its saved preference.

For native input stress testing, run `./tools/Test-UltraPXL.ps1 -Executable ./target/release/UltraPXL.exe -Rounds 1` in PowerShell on Windows. The script uses isolated preferences and ten numbered PNG copies. It checks selection order, release, focus loss and preference round trips at all speeds, and reports process handles and private commit. It forces hidden-window paints, so it cannot measure refresh cadence. Separate Rust tests verify every pixel and index through a 500-step mixed-format route including intentional missing files, and through rapid reopens and reversals.

For comparisons, use [Compare-UltraPXL.ps1](../tools/Compare-UltraPXL.ps1) with two builds that support the same benchmark command. Each trial runs both builds and alternates the order between trials. It checks the sequence of positions and dimensions and saves individual reports, `Summary.csv` and `Steps.csv` under a fresh results directory. Use the same local files throughout. Both builds must support optional `-DwellMs` and `-Roundtrip` arguments if used. Pass `-FitOnly` to compare two builds that support `--fit-only`. The summary gives the median, nearest-rank p95, worst Fit submission, worker wait and private memory. The default loop does not enforce the held-key interval.

`Steps.csv` gives separate median and worst wait plus Fit times for each visit, including the first open and the return leg. Positive `DeltaFitMs` means the candidate was slower. Supply `-MaxFitIncreaseMs` with a millisecond allowance to fail the comparison if any visit's median increases by more than that amount. The reports are written before the failure. Use repeated trials and choose the allowance based on run-to-run variation. Position and dimensions cannot distinguish files of identical size in pixels.

Build the baseline revision first. Save a copy under a new name before changing the source. Use the same toolchain and release profile for the candidate.

```powershell
cargo build --release --locked
Copy-Item -LiteralPath .\target\release\UltraPXL.exe -Destination .\target\baseline.exe

# After applying the change under test, rebuild and compare.
cargo build --release --locked
.\tools\Compare-UltraPXL.ps1 -InputPath .\crates\ultrapxl-image\tests\fixtures -Baseline .\target\baseline.exe -Candidate .\target\release\UltraPXL.exe -Trials 2 -OutputDirectory .\target -DwellMs 65 -Roundtrip
```

The bundled grids verify that both builds visit the same positions and dimensions. For useful timings, replace `-InputPath` with a local folder containing representative images. Include a mix of small and large files, EXIF rotations and transparent images. Record their order, dimensions and sizes. The [measurement protocol](#measurement-protocol) explains which runs are comparable.

The historical 0.1.1 comparison used an instrumented build based on `62c85fd` with the 0.1.2 benchmark harness. The original 0.1.1 executable has no benchmark command. The intermediate 0.1.2 and 0.1.3 builds and that instrumented executable are unavailable in the tracked source. For a historical comparison between two tracked versions, use 0.1.5 (`34f72eb`) and 0.1.6 (`ff974d3`).

### Desktop results for 0.1.16

Compared Windows x64 releases 0.1.15 (`748334b`) and 0.1.16 on a Ryzen 7 7700 and RTX 4070. The hidden synchronized flip benchmark alternated builds with 65 ms dwell. Large-image routes ran six times per build and the 4K route twice. Order, dimensions and codecs matched. Times are median selection wait plus Fit submission, excluding the first open except on the single-image route. Peak memory is the highest total process working set over the whole route.

| Route and timed selection | Wait + Fit, 0.1.15 → 0.1.16 | Peak MiB, 0.1.15 → 0.1.16 |
| --- | ---: | ---: |
| 60 4K JPEGs, round trip | 3.39 → 3.40 ms | 234.5 → 235.0 |
| 151 MP grayscale PNG, JPEG and TIFF, round trip | 228.64 → 217.44 ms | 353.2 → 353.5 |
| 6500 × 16000 opaque PNG on a three-image route with transparency | 130.30 → 131.91 ms | 767.3 → 767.3 |
| 16384 × 16384 dense RGB PNG, single open | 1598.44 → 1587.04 ms | 831.7 → 831.9 |

The 4K 95th percentile went from 5.20 to 5.55 ms. Both builds had a ready neighbor on 229 of 236 subsequent selections. Median 100% submission on the grayscale route rose from 3.12 to 4.40 ms. Treat small differences cautiously given the sample sizes and variation between runs. These timers exclude physical scanout.

#### Dedicated GPU memory and inspection

In a separate native window starting at 1240 × 760, open the same 151 MP grayscale TIFF at Fit and sample `DedicatedUsage` from `Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory` for the viewer process. After 5.5 seconds, dedicated GPU memory went from **647.3 to 20.5 MiB**. Four repeated Fit cycles with 1.55 seconds to settle and 650 ms for counters gave 647.3–647.6 versus 20.5–20.6 MiB. The CPU retains full resolution. The first jump to 100% after idle needs a fresh GPU upload. Median wall time for synchronous key down, key up and forced paint went from **1.73 to 5.31 ms** over those four cycles per build.

The reduction applies to settled Fit on large stills. Initial GPU usage can increase. One active Fit sample on the 151 MP PNG went from 647.2 to 663.7 MiB. Tiles now include more neighboring pixels when zoomed far out. A uniform white test had reproduced a dark line at x = 216 in a 406 × 228 view, with a channel reading of 191 instead of 255. GPU readback now passes at five reductions. The cached Fit layer also matched the original draw and returning to 100% restored full detail.

#### Coverage and open checks

- 193 automated tests passed in each of debug and release, with eight additional opt-in checks run separately. Checks included seven large-frame comparisons, a 222-file WIC corpus and 17 RAW developments matching stock LibRaw byte for byte. Sixteen RAW files supplied previews.
- Three tagged AVIFs matched the SDR reference and the expected FP16 buffer before presentation. Six linear decoder fixtures exercised precision conversion. Windows HDR was inactive during testing. Physical HDR luminance and color remain unverified.
- A 100,001-path synthetic gallery tested ordering. An 11,000-transition worker test simulated draw completion. A separate release benchmark actually rendered Fit and 100% on 10,001 ordered visits across 5,001 numbered copies of five small fixtures at zero dwell. That round trip took 112.53 seconds. Peak total working set reached 54.3 MiB and private working set measured 18.5 and 18.6 MiB near visits 100 and 10,000.
- Native input checks covered 96 held-key selections at three speeds, release and focus loss, mixed sizes, inspection, RAW previews, settings, filmstrip scrolling and toolbar focus. The extracted portable build visited 236 positions across 12 galleries. The ZIP included a 99-package inventory. Its extracted executable matched the tested release by SHA-256 and passed a fresh 48-step navigation run and feature checks. The installer test verified registration and removal for 41 extensions in an isolated registry tree.
- Run the following separately with a new report filename. The hidden viewer uses temporary settings and eight small still and animated fixtures. Each selection must arrive in order. Look for the final `Settled` sample and check memory, handles and threads for sustained growth. A short run verifies the harness only.

```powershell
.\tools\Test-UltraPXL.ps1 -Executable .\target\release\UltraPXL.exe -Endurance -DurationSeconds 28800 -SampleSeconds 30 -Report .\target\endurance.csv
```

The eight-hour result is pending. Remaining checks include clean Windows 10 and 11 installs, physical low-memory and integrated GPU systems, actual 180 Hz pacing, monitor and device transitions, sleep and resume, Narrator, Snap, printing and real Recycle Bin behavior with disposable files.

### Desktop results for 0.1.15

Compared Windows x64 releases 0.1.14 (`9a36c30`) and 0.1.15 on a Ryzen 7 7700 and RTX 4070. Each route ran twice per build in alternating order with a 65 ms dwell and synchronized flip presentation. The visits matched in order, dimensions and codec. The table gives the median selection wait plus Fit draw, excluding the first open except for the single-image route. Peak memory is the highest total process working set on the whole route. Dedicated GPU memory is separate. These hidden-window tests measure submission, not when the pixels reach the display.

| Route and timed selection | Wait + Fit, 0.1.14 → 0.1.15 | Peak MiB, 0.1.14 → 0.1.15 |
| --- | ---: | ---: |
| Three 151 MP grayscale PNG, JPEG and TIFF grids, round trip | 303 → 217 ms | 1,222 → 353 |
| 6,500 × 16,000 opaque PNG on a three-image route with transparency | 134 → 132 ms | 866 → 767 |
| Single 16,384 × 16,384 dense RGB PNG | 1,697 → 1,593 ms | 1,092 → 832 |
| 60 ordinary 4K JPEGs, 119 visits per run | 3.46 → 3.58 ms | 235 → 234 |

**Trade-offs.** Each grayscale grid retained 144 MiB of samples instead of 576 MiB. The median Fit draw alone rose from 66 to 74 ms and the subsequent 100% draw from 4.0 to 5.4 ms. For the two opaque color PNGs the Fit draw rose from 44 to 61 ms and 117 to 145 ms. Expanding samples for upload takes time, particularly when Fit needs the entire frame. Faster decoding offset that cost in these runs. There were only two observations per build for each color image. Ordinary 4K frames kept the same layout and had 228 ready predictions out of 236 selections in each build. Their 95th percentile wait plus Fit was 9.07 and 8.98 ms.

**Why keep all samples?** Reading isolated 1024 × 1024 regions near the bottom of a 151 MP grid through WIC took about 140 ms for PNG and 53 ms for JPEG in a local probe. The viewer reads sequentially once, then expands visible regions from RAM. This avoids repeated file reads while panning. Full-frame exports, overlapping selections and driver allocations can still increase memory use.

**Checks.** [Full-frame comparisons](../CONTRIBUTING.md#optional-large-image-comparison) matched every expanded byte for seven files, including five compact frames, an alpha grid and a narrow panorama. A separate 222-photo corpus matched WIC. Hardware readback compared packed and BGRA tiles at actual size across rotations and pans with and without a display profile. Tests also cover thumbnails, print preparation and clipboard layout. The extracted portable build visited 225 positions across 11 galleries in order.

A separate native input test mixed small files and the three 151 MP grids. Each build completed two runs of 19 ordered steps and three inspections, including held keys, reversals, panning and rotation. With the last large TIFF displayed for 5.5 seconds, private working set fell from 690–726 MiB to 247–281 MiB. Peak total working set across this route fell from 1,421–1,437 MiB to 510–556 MiB. The test checked window titles for order. It cannot establish visible pacing.

### Desktop results for 0.1.14

Compared the 0.1.13 release (`e39ad6f`) with 0.1.14 on Windows x64, Ryzen 7 7700 and RTX 4070. Two trials alternated build order on each route at 65 ms dwell. Both builds had the same optional four-thread LibRaw build. The following numbers are median worker decode times per image. They exclude presentation, and can include work finished before selection.

| Input | 0.1.13 | 0.1.14 |
| --- | ---: | ---: |
| 4K BT.2020 PQ AVIF, two cases | 925 / 1,083 ms | 291 / 410 ms |
| 4K BT.2020 HLG AVIF, two cases | 693 / 742 ms | 374 / 461 ms |
| 4K BT.709 PQ AVIF, two originals | 247 / 340 ms | 246 / 348 ms |
| 16-bit RGB, RGBA and RGB PNG ramps | 33 / 32 / 43 ms | 19 / 32 / 26 ms |

**Camera files.** All 17 developments matched stock LibRaw byte for byte, including the final BGRA conversion. The conversion now initializes pixels directly in reserved memory. An isolated 23.94 MP buffer test over eight paired iterations reduced median conversion time from 18.1 to 11.9 ms for gray and from 20.3 to 17.6 ms for RGB. This removes an extra write but preserves the same output allocation. The six-camera full decode totals were 7.00 and 7.04 seconds. The Leica monochrome DNG was 513 and 517 ms, with overlapping measurements. The Sony sample was about 30 ms slower in the two-trial comparison. A separate five-trial Leica and Sony route gave medians of 464 and 447 ms before and 468 and 445 ms after. The Sony slowdown did not reproduce. Forcing the stock decoder or changing compiler optimization flags produced no consistent overall win, so decoder selection is unchanged.

**Browsing.** On 60 ordinary 4K JPEGs out and back, the first two trials gave median / p95 wait plus Fit submission of 3.39 / 6.56 ms before and 3.43 / 6.59 ms after. Three additional trials gave 3.43 / 7.12 ms before and 3.41 / 7.69 ms after. The slowest individual differences moved between visits. These runs show similar typical navigation with some tail variation. On a three-trial repeat, the two original BT.709 files decoded in 253 and 334 ms before and 254 and 337 ms after. This change targets other AVIF color profiles.

**Memory.** Maximum total working set went from 288 to 280 MiB on the four BT.2020 cases, 150 to 149 MiB on the PNG ramps and 710 to 705 MiB on the camera route. In separate concurrent 30-second idle checks, private working set went from 57 to 61 MiB for HLG, 64 to 64 MiB for the RGBA ramp and 144 to 139 MiB for the X-T2. These spot checks do not establish a general memory saving.

**Color checks.** The 4K BT.2020 timings use changed color tags on two existing photographs to isolate conversion cost. They are synthetic cases. All 16 original and metadata cases matched heifer's SDR pixels, including missing peak and varied peak metadata. Three separate 10-bit SVT-AV1 ramp fixtures exercise BT.709 PQ, BT.2020 PQ and BT.2020 HLG in the regular suite. These checks do not measure native HDR or panel accuracy.

On a grayscale ramp through all 65,536 sample values, the previous PNG path differed from nearest rounding in 8,007 color-channel bytes. The new path matched the numerical reference for grayscale, RGB and their alpha variants. A rotated ramp with a partial final band matched its Adam7 counterpart. The separate WIC comparison matched 218 JPEG and four WIC decodes. That comparison covers the original 8-bit path.

**Large stills.** The previous build rejected the 32,768 × 337 and 311 × 25,000 PNGs and a 12,288 × 12,288 grid. The new build opened these at full resolution. A GPU readback test checks both ends and the center seam of a 32,768-pixel panorama at 100% zoom with Windows scaling set to 125%. It checks normal rendering and forces a tiled pass when the device can upload the entire bitmap. A single 16,384 × 16,384 PNG required a 1 GiB frame and reached 1,091 MiB total process working set. A round trip across three 151 MP JPEG, TIFF and PNG grids reached 1,222 MiB as the outgoing and incoming frames overlapped. Those frames bypass preloading. GPU allocations and decoder scratch are separate from the frame limit.

**Verification.** The debug and release suites each passed 153 tests. Formatting and Clippy with warnings denied passed. The extracted portable build completed 225 positions across 118 files in 11 folders. Each return leg preserved dimensions and order. A separate copy with just the stock DLL opened the preview-free Sigma fp DNG. Hidden input checks covered 96 ordered native steps at three speeds, seven feature selections, ten RAW taps with a reversal in each preview mode and 22 more taps through panoramas, color ramps and large grids.

### Desktop results for 0.1.13

Compared 0.1.12 (`e41d7a2`) with a release build using [parallel LibRaw](../CONTRIBUTING.md#camera-raw-setup) on the Ryzen 7 7700 / RTX 4070 desktop. Two trials alternated build order with the same files, 65 ms requested dwell and matching positions and dimensions. The table reports worker decode time. It excludes rendering and display latency. Camera previews are separate from full development.

| Input | 0.1.12 | 0.1.13 |
| --- | ---: | ---: |
| Orion 4K PQ AVIF, first open | 899–912 ms | 242–256 ms |
| Pleiades 4K PQ AVIF | 990–1,005 ms | 330–331 ms |
| Fujifilm X-T2 RAF | 9.32–9.45 s | 3.05 s |
| Leica M Monochrom DNG | 471–481 ms | 504–507 ms |
| Six camera files, sum of full decodes | 16.17–16.54 s | 6.88–6.98 s |

**Memory.** Maximum total working set across trials was 217 MiB in both AVIF runs and rose from 652 to 705 MiB on the six-camera route. A preliminary eight-thread RAW run peaked at 798 MiB. The optional build caps the team at four. In separate concurrent single-file checks, 30-second private working set went from 63 to 57 MiB on Orion and 122 to 118 MiB on the X-T2. Idle results are spot checks. System load and filesystem caches were uncontrolled.

**Fidelity.** Both [PQ images](../CONTRIBUTING.md#optional-hdr-avif-comparison) matched heifer’s SDR output byte for byte. This covers opaque 10-bit BT.709 PQ with explicit peak metadata. It does not validate native HDR. Stock and four-thread LibRaw produced identical developed pixel bytes across 17 camera files using the same white balance and transfer settings. The [camera corpus check](../CONTRIBUTING.md#optional-camera-corpus) found 16 embedded JPEG previews. The Sigma fp opened directly. On the X-T2, a 1920 × 1280 preview took about 8 ms and the developed frame was 6032 × 4028.

**Regression checks.** Both debug and release passed 144 tests each. A 60-image 4K JPEG round trip produced 236 navigation samples per build across two runs, excluding first opens. Median / p95 wait plus Fit submission was 3.07 / 9.23 ms before and 3.06 / 7.61 ms after. The hidden native test completed 96 ordered steps and seven feature selections. A separate six-camera route passed ten taps including a reversal with previews enabled and again with previews disabled. The WIC reference comparison matched all 222 images in a mixed-size folder.

The extracted portable build completed 200 positions across eight folders containing 104 files. Each route returned through the same dimensions in reverse order. The large-grid route reached 866 MiB total working set. A separate copy with just the stock RAW DLL developed the Sigma fp sample successfully.

### Desktop results for 0.1.12

On Windows x64, 141 tests passed in each of the debug and release suites. Both opt-in corpus checks also passed. The WIC comparison matched 451 decodes after applying the same working-space policy to both paths. The camera check covered 17 RAW files. Formatting and Clippy with warnings denied passed. A Direct2D readback check caught and fixed a tile offset at 125% scaling. It now compares single-bitmap and tiled rendering at actual pixels, across seams, corners and all four rotations. A simulated Display P3 monitor test checked that restoring the original display profile restored the original render and left the CPU photo unchanged. This does not measure physical panel output.

**Format coverage.** A local gallery of 104 images in eight folders completed 200 positions with 65 ms requested dwell on a forward and reverse pass through each folder. The benchmark checked selection order, submitted Fit and actual-pixel draws and verified dimensions on return. The original 68 files included 16 previously failing cases. The extra 36 comprised six cameras, 14 HEIF layouts, 13 color charts and three large grid images.

- [LibRaw](../tools/Install-LibRaw.ps1) developed all 17 camera files. Sixteen had a usable embedded JPEG. The Sigma fp DNG had none. Full development on the Fujifilm X-T2 took roughly nine seconds in this run. Camera JPEGs can differ from developed pixels. The [optional corpus test](../CONTRIBUTING.md#optional-camera-corpus) checks actual decoded frames.
- Both original HEIF payload variants matched their independent JPEG or RGBA references. Six alternate compression layouts of the same RGB scene produced identical decoded pixels.
- Both Photoshop composites opened. The RGB preview and alpha planes matched reference pixels. The CMYK comparison against LittleCMS differed by up to three 8-bit levels on opaque color channels. On the synthetic tagged JPEG, PNG, WebP and APNG opening frames, the largest observed difference from a relative-colorimetric LittleCMS reference was four levels per channel. The sRGB and invalid-profile fallback checks matched exactly.
- The 10,916 × 9,985 JPEG XL used a 415.8 MiB output buffer. A separate stress route used a 16,384-pixel-wide grid and two images above 100 MP. The latter route peaked at about 867 MiB of total process working set as large buffers overlapped. The 512 MiB ceiling applies to a single decoded output. It does not cap the process, decoder scratch or GPU memory.

**Performance against 0.1.8.** Two release trials alternated the run order on the Ryzen 7 7700 / RTX 4070 desktop. Each cell shows 0.1.8 → 0.1.12. Counts exclude the first open. Timing covers the CPU wait and Fit submission. The hidden benchmark uses the working sRGB frame and excludes the optional upload transform for a non-sRGB monitor, on-screen presentation and animation playback. Private memory is median resident private working set after drawing.

| Route and dwell | Steps per build | Median Fit (ms) | p95 Fit (ms) | Private (MiB) |
| --- | ---: | ---: | ---: | ---: |
| 222 mixed JPEGs, 100 ms | 442 | 4.59 → 4.24 | 43.49 → 32.00 | 333.7 → 308.6 |
| 60 4K JPEGs, 65 ms | 118 | 3.06 → 3.10 | 5.64 → 6.48 | 166.5 → 174.8 |
| 38 mixed samples, 65 ms | 74 | 1.17 → 1.26 | 52.86 → 53.52 | 72.2 → 74.6 |

The two PQ HDR AVIFs take considerably longer with SDR tone mapping. Opening the first 4K example took 956–978 ms against 254–257 ms. The worst subsequent Fit in this folder rose from about 203 to 863 ms. These outliers are easy to miss in a median or p95. The previous version displayed the coded values. This comparison includes the cost of converting to SDR. JPEG performance differences varied by folder. Two trials cannot establish a general speed improvement.

**Input checks.** Three native rounds completed 144 navigation steps with 509–511 handles sampled, ending at 509. Seven additional selections exercised playback and saved preferences. An isolated hidden-window test advanced across six camera files and back using ten quick taps. The selection changed in order and stayed on the first file after late work finished. This checks selection behavior independently of full development time. A fresh extraction of the local portable ZIP opened PNG, PSD, DNG with LibRaw, and HEIF successfully.

### Desktop results for 0.1.8

The hidden benchmark measures first stills with default sorting, no playback and no optional panels. The [native input test](../tools/Test-UltraPXL.ps1) with `-Features` and the [GPU tests](../crates/ultrapxl-desktop/src/benchmark/tests/gpu.rs) exercise the interactive paths separately.

**Regression checks.** The Windows x64 build passed 120 tests in each of debug and release. The separate corpus check matched all 451 reference decodes against WIC, including 432 JPEGs, 14 PNGs and five bundled fixtures. That comparison covers the existing paths. New codec fixtures and animation tests run separately. A 14-file gallery with three animations, SVG, PSD and nine still samples completed all 27 positions in a round trip.

The final native input run completed 96 navigation steps over three speeds and two rounds, with 505 handles at each sample. Seven additional selections exercised animation controls, remapped keys, a 350 ms slideshow and saved preferences. GPU readback tests checked the displayed pixels. Printing was tested on an in-memory drawing surface. No printer job was submitted. The installed Windows RAW decoder failed to initialize, so successful decoding of a real camera file remains unverified.

**Browsing comparison.** On the Ryzen 7 7700 / RTX 4070 desktop, alternating release builds visited the same positions and dimensions across 1,098 transitions per build. Each cell shows 0.1.6 → 0.1.8. The figures pool trials after the initial open. Fit time includes waiting and submitting the draw, excluding monitor scanout. The p95 uses nearest rank. Private memory is the median resident private working set sampled after each draw. Peak refers to the highest total process working set.

| Route and dwell | Trials | Steps per build | Median Fit (ms) | p95 Fit (ms) | Private (MiB) | Peak (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 222 mixed JPEGs, 100 ms | 2 | 442 | 4.57 → 4.34 | 28.83 → 26.83 | 289.3 → 295.1 | 687.0 → 697.0 |
| 60 4K JPEGs, 65 ms | 8 | 472 | 3.17 → 3.17 | 5.82 → 5.88 | 172.3 → 171.5 | 228.6 → 239.6 |
| 10 large JPEGs, round trip, 100 ms | 2 | 36 | 54.94 → 54.78 | 169.44 → 155.41 | 352.8 → 357.5 | 543.0 → 551.7 |
| 14 photographic PNGs, round trip, 65 ms | 2 | 52 | 1.99 → 2.05 | 63.66 → 66.90 | 134.4 → 124.2 | 418.1 → 410.6 |
| JPEGs 065–071, round trip, 65 ms | 8 | 96 | 2.81 → 3.75 | 107.03 → 107.27 | 252.2 → 240.6 | 402.6 → 402.9 |

The median forward transition from 068 to the 51.9 MP panorama 069 was 48.44 → 47.19 ms over eight runs. The short route overall slowed by 0.94 ms at the median. The two mixed JPEG trials also took longer to reach the first Fit in 0.1.8 (188–206 ms versus 169–173 ms). The 4K and short routes include two trials each after the final UI and drawing error handling changes. Small samples, caches and background activity limit what these differences predict for other folders. The larger set of bundled decoders increased the release executable from about 1.7 to 8.8 MB.

### Desktop results for 0.1.6

**Checkout verification.** A fresh export of `ff974d3` on Windows x64 passed formatting, Clippy with warnings denied, a locked release build and 88 tests in each of debug and release. The one ignored corpus check ran separately on the five bundled files (one Rust JPEG and four WIC results). The hidden native test passed 48 steps across the three speeds. The benchmark visited positions 1, 2, 3, 4, 5, 4, 3, 2, 1. Comparing two copies of that build verified the comparison script. The performance results below come from separate runs.

Compared release builds 0.1.5 (`34f72eb`) and 0.1.6 on the Ryzen 7 7700 / RTX 4070 desktop. The local mixed folder contained 222 JPEGs for this run. Both builds used the same files, synchronized flip presentation and alternating run order. Each row pools transitions after the first file of each trial. Timing is request through Fit submission, in milliseconds, with nearest-rank p95. Private memory is the median of samples taken after drawing. The figures exclude monitor scanout and dedicated GPU memory.

| Route and dwell | Steps per build | 0.1.5 median / p95 | 0.1.6 median / p95 | Private MiB, 0.1.5 → 0.1.6 |
| --- | ---: | ---: | ---: | ---: |
| Mixed JPEGs, 2 passes at 100 ms | 442 | 4.81 / 29.47 | 4.34 / 27.76 | 310.10 → 316.28 |
| 60 progressive 4K JPEGs, 2 passes at 65 ms | 118 | 3.67 / 36.62 | 3.17 / 6.78 | 164.30 → 169.30 |
| 065–071, 3 roundtrips at 65 ms | 36 | 3.82 / 133.70 | 2.86 / 107.75 | 257.17 → 258.36 |
| 10 large and neighboring JPEGs, 2 roundtrips at 100 ms | 36 | 61.66 / 170.10 | 54.76 / 148.66 | 364.21 → 359.04 |
| 14 photographic PNGs, 2 roundtrips at 65 ms | 52 | 2.09 / 83.65 | 1.89 / 63.73 | 127.48 → 123.78 |
| Eight mixed-format files, 2 roundtrips at 65 ms | 28 | 2.86 / 11.11 | 3.05 / 10.12 | 133.84 → 133.57 |
| 065–071, 3 Fit-only roundtrips at 0 ms | 36 | 6.44 / 190.53 | 6.22 / 169.27 | 249.68 → 235.25 |
| Eight mixed formats, 3 Fit-only roundtrips at 0 ms | 42 | 5.61 / 100.56 | 5.64 / 102.20 | 132.67 → 132.47 |

All 790 transitions per build agreed on order and dimensions. The native held-key script completed three rounds per speed (144 steps). At 65 ms, the progressive 4K run had 116 of 118 photos already decoded on selection, up from 75. Across all 120 frames including initial opens, median original decode time fell from 127.26 to 86.89 ms. For the 068 → 069 transition on the short 65 ms route, forward submissions took 74–78 ms before and 45–47 ms after. At 100 ms in the mixed set both builds already had the image ready. The two submissions for 069 were 34.85 and 30.89 ms before, 59.64 and 25.97 ms after. Faster decoding cannot remove a graphics upload or driver wait.

**Costs.** Mixed peak total working set rose from 679.96 to 701.20 MiB and worst submission from 208.47 to 224.71 ms. The worst photographic PNG step rose from 116.48 to 133.15 ms. The short JPEG route peaked at 381.72 → 402.75 MiB. The JPEG path holds a bounded compressed copy during decoding. With 068 open and 069 predicted, private memory at 30 seconds was 24.36 → 24.29 MiB, with zero speculative bytes after five seconds. The executable grew from 1,106,432 to 1,697,792 bytes. These are local observations. No laptop, real display latency or long-running GPU memory measurements were made.

**Choice of codecs.** The independent comparison found pixel differences on all 16 color JPEGs tried with jpeg-decoder 0.3.2. The selected zune-jpeg path matched the reference on all 218 eligible mixed-folder JPEGs. The other four were grayscale and used WIC. A streaming JPEG reader was slower than bounded contiguous input on 069. Splitting ordinary WIC reads into 2 or 8 MiB bands also increased aggregate decode times in local trials. The Rust PNG path improved the photographic samples, but two highly compressible RGBA images decoded about 2.7 times faster in WIC. This led to [selective dispatch](architecture.md#decoding-engine). Each choice is subject to reevaluation when the codecs change.

**Verification.** The opt-in reference test checked 493 files across six folders (222 mixed JPEGs, 14 photo PNGs, 32 other PNGs, eight mixed formats, seven EXIF variants and 210 generated JPEGs). All dimensions and BGRA bytes matched WIC. Of those checks, 420 exercised the Rust JPEG path, 27 the Rust PNG path and 46 the fallback. Eight generated WebPs were compared separately against 0.1.5. A cancellation experiment signaled 50 ms after admission, ten trials each on 069 and a 36 MP PNG. Worker return took 5.2–6.2 ms for JPEG and 3.0–4.8 ms for PNG. The next full decode on the same worker reproduced the original pixels.

### Reference pixel check

To repeat the pixel check, substitute an absolute path to a folder of valid local files supported by WIC. The example uses the bundled grids. It checks one directory of JPEG, PNG/APNG, GIF, TIFF, BMP and ICO files and holds two full frames per comparison. Both RGB paths receive the same source profile conversion before comparison. This isolates decoder differences. Independent color patches check the transforms. Dedicated codec tests cover WebP and the added still formats.

```powershell
$previous = $env:ULTRAPXL_PARITY_DIR
try {
    $env:ULTRAPXL_PARITY_DIR = (Resolve-Path .\crates\ultrapxl-image\tests\fixtures).Path
    cargo test --release --locked -p ultrapxl-image --lib corpus_pixels_match_wic -- --ignored --nocapture
} finally {
    $env:ULTRAPXL_PARITY_DIR = $previous
}
```

### Desktop results for 0.1.5

Compared the 0.1.4 release at `d4cd60e` with 0.1.5 on the same Ryzen 7 7700 and RTX 4070. The harness alternated build order, checked position and dimensions, and used synchronized presentation throughout. Every candidate frame reported `flip`. Each row pools navigation samples across trials, excluding the first open. Times cover request through Fit submission, including any wait for a frame and the DXGI Present call. The p95 uses nearest rank. The hidden window cannot measure when the monitor displays the result. Desktop activity, filesystem caching and GPU clocks were uncontrolled.

| Route | Steps per build | 0.1.4 median / p95, ms | 0.1.5 median / p95, ms | Median private MiB, 0.1.4 → 0.1.5 |
| --- | ---: | ---: | ---: | ---: |
| 223 mixed JPEGs, two passes, 100 ms | 444 | 30.53 / 54.38 | 4.14 / 30.56 | 379.79 → 314.93 |
| 60 same-size 4K JPEGs, two passes, 100 ms | 118 | 25.24 / 46.61 | 3.42 / 7.71 | 158.70 → 163.77 |
| Eight BMP, PNG, TIFF, JPEG and GIF files, three roundtrips, 65 ms | 42 | 27.16 / 47.95 | 3.23 / 9.24 | 133.85 → 130.27 |
| JPEGs 065–071, two roundtrips, 65 ms | 24 | 33.14 / 159.27 | 2.53 / 133.81 | 271.95 → 246.76 |
| JPEGs 065–071, three Fit-only roundtrips, 100 ms | 36 | 39.91 / 128.89 | 3.53 / 96.20 | 266.73 → 240.52 |
| Five large JPEGs and their preceding photos, three roundtrips, 100 ms | 54 | 87.89 / 207.47 | 62.49 / 181.68 | 229.87 → 358.29 |

**Zero-dwell stress.** Five mixed-format roundtrips added 70 steps per build. Median submission was similar (5.62 → 5.53 ms) and p95 increased from 88.80 to 103.50 ms, with p95 worker wait rising from 83.34 to 94.51 ms. Three zero-dwell roundtrips over 065–071 added 36 steps, with median 10.65 → 5.48 ms and p95 200.38 → 197.39 ms. These requests run immediately after drawing and can outrun prediction. The complete comparison covered 824 transitions per build. Every pair matched in order and dimensions.

**Opening 069 from 068.** Both mixed-folder passes found the full 12316 × 4218 image ready. The step took 72.43 and 57.67 ms in 0.1.4 and 25.62 and 27.68 ms in 0.1.5. At a 65 ms dwell on the shorter route, both builds caught the decoder mid-flight. The candidate took 74–79 ms forward and 134–135 ms on return. The viewer still waits for the full frame.

**Cost of the largest images.** Mixed-folder peak total working set fell from 770.87 to 697.16 MiB. The worst Fit submission rose from 233.76 to 250.37 ms. The latter included 140 ms waiting for a 13206 × 6853 photo and 109 ms uploading it. The separate 100% draw on the mixed set improved at the median (29.76 → 7.73 ms) but its p95 rose from 42.84 to 45.07 ms. Back-to-back draws can move a driver wait to the following draw. The large-file route repeats positions 82–83, 96–97, 110–111, 179–180 and 210–211 from the mixed set. Across twelve 90.5 MP requests per build, median time improved from 185.41 to 170.21 ms and worst time rose from 211.85 to 226.31 ms. These files exceed the prediction budget and require a fresh decode.

**Memory between frames.** Samples immediately after drawing can catch an outgoing allocation being retired. The large-file route above peaked at 550.24 → 548.59 MiB total despite its higher median private reading. A follow-up at 150 ms dwell polled private working set externally with a 5 ms sleep, starting at the first CSV frame. In two runs per build the time-sampled means were 308.2 and 299.6 MiB for 0.1.4 and 309.4 and 306.8 MiB for 0.1.5. For example, one small frame sampled at 355 MiB had fallen to 124 MiB by the sixth poll. With 068 held open, the two builds used 219.35 → 222.96 MiB private at half a second and 20.96 → 24.62 MiB after 30 seconds. Both had zero speculative bytes by five seconds. These measurements exclude dedicated GPU memory.

**Other experiments.** Updating large textures in place could keep an extra upload allocation resident. Creating fresh large textures reduced the end-of-route private reading from about 137 to 74 MiB in a mixed-format trial. Uploading in 4 MiB strips increased peak memory on the seven-photo route. Explicit immutable D3D11 textures gave no consistent benefit. Neither alternative shipped. An isolated optimized sort comparison on 100,000 generated paths in one directory took 116.1 → 38.9 ms shuffled and 7.4 → 6.4 ms ordered (upper middle of 12 alternating trials, excluding path creation and file I/O). The benchmark verified identical order.

**Correctness.** The [GPU tests](../crates/ultrapxl-desktop/src/benchmark/tests/gpu.rs) read back pixels before Present. They cover four rotations, four DPI settings, repeated resizes, a transparent replacement, Fit, two 16 MiB textures and panning at 100% to the final pixel. Hardware-specific readback skips when a flip chain cannot be created. Both tests ran on this desktop. Separate tests cover the window fallback after reset. The hidden native hold test passed three rounds per speed, 144 steps with release and focus-loss cancellation, with 505 handles at every round boundary. Visible 180 Hz presentation, other drivers, real hardware removal and laptop behavior remain unverified.

### Desktop results for 0.1.4

The first hidden draw now overlaps device creation and decode. The historical viewer already started its decoder before drawing the window, so the change in the benchmark's first row alone cannot quantify real startup improvement.

The table compares the final 0.1.4 release build with the saved 0.1.3 build on the same Ryzen 7 7700 and RTX 4070 desktop. The runs alternate which build goes first. Navigation excludes opening the first photo. Latency combines the request-to-ready wait and Fit draw submission. Percentiles use the nearest rank. Private working set is sampled after Fit and the additional actual-size draw. Peaks include shared pages. All measurements use the default presentation mode.

| Route and metric | 0.1.3 | 0.1.4 |
| --- | ---: | ---: |
| Mixed 223 JPEGs, 100 ms dwell, two passes, median / p95 | 34.24 / 57.09 ms | 32.86 / 54.89 ms |
| Mixed, worst transition | 317.25 ms | 208.32 ms |
| Mixed, p95 worker wait | 14.25 ms | 0.39 ms |
| Mixed, median private / peak total working set | 344.92 / 733.19 MiB | 368.14 / 742.16 MiB |
| 60 4K JPEGs, 100 ms dwell, three passes, median / p95 | 36.22 / 49.11 ms | 34.82 / 46.86 ms |
| 4K, worst transition | 70.33 ms | 82.13 ms |
| 4K, median private / peak total working set | 164.23 / 223.87 MiB | 159.20 / 228.53 MiB |
| Photos 065–071, 450 ms dwell, two roundtrips, median / p95 | 33.06 / 60.84 ms | 33.44 / 60.96 ms |
| Same slow route, worst transition | 61.15 ms | 76.48 ms |
| Same slow route, median private / peak total working set | 277.82 / 410.20 MiB | 251.48 / 377.36 MiB |
| Eight mixed-format files, twelve roundtrips, median / p95 | 30.65 / 55.91 ms | 33.09 / 58.04 ms |
| Same mixed-format route, worst transition | 194.41 ms | 180.43 ms |
| Same mixed-format route, median private / peak total working set | 126.54 / 235.00 MiB | 127.92 / 235.00 MiB |

In the mixed folder, 426 of the 444 transitions used a fully ready prediction, six joined an ongoing decode and twelve required decoding on demand. The 068 to 069 worker waits were 0.16 and 0.11 ms on the new build. Full Fit submissions were 54.89 and 85.41 ms. The worker improvement does not remove the cost of uploading and presenting a large image.

The slow route shows the memory benefit of using one predicted neighbor instead of two. Fast mixed browsing still uses substantial memory. Median private memory increased by 23.22 MiB on that route. The worst observed 4K and slow-route transitions also increased. These runs show no universal speed or memory win. Compare like-for-like runs within this table. Results from the earlier 0.1.3 development session used different system load and presentation timing.

An early candidate started the second image too late during device setup. Each of six 4K runs spent 45–68 ms waiting for the second image. Starting a prediction from the worker when the initial folder hint is ready reduced those waits to 0.24–34.27 ms in the final three runs. The first transition can still wait for a decode.

**Regression checks.** Across 813 transitions per build the two executables agreed on file position and dimensions. The mixed-format test covered eight synthetic BMP, PNG, TIFF, JPEG and GIF files, including two 4352 × 4096 frames. It ran four roundtrips per dwell at 0, 65 and 150 ms. Its median worker wait fell from 0.41 to 0.28 ms, but the overall median through draw submission rose by 2.44 ms. EndDraw alone accounted for a median 29.57 ms on the candidate. Presentation timing varied widely across repeated runs. Keep both executables for visible comparison before promoting the candidate.

The release viewer passed 20 consecutive runs of 26 runtime and viewer tests. The burst test alone exercised 10,000 queued steps and 320,640 injected repeats across those runs. A separate Win32 smoke test passed 144 steps across 65, 100 and 150 ms settings, including cancellation on release and focus loss. Handles ranged from 373 to 375 and private commit varied by at most 0.04 MiB within a speed over three rounds. This short test cannot exclude long-term leaks. All eight synthetic file hashes were unchanged.

With 068 open and 069 predicted, the 0.1.4 private working set dropped from 219.28 MiB at 0.5 seconds to 21.11 MiB at 5 seconds and 20.93 MiB at 30 seconds. Both speculative counters were zero at 5 seconds. A separate set of 30 fresh processes per build opened the same one-file folder containing a 4256 × 2832 JPEG. Median hidden benchmark time from the open request to first Fit submission was 224.99 ms in 0.1.3 and 197.38 ms in 0.1.4. This includes the changed overlap in the benchmark. The candidate measured 199.87 ms from benchmark entry to submission. Actual visible launch and native screen presentation remain unmeasured.

**Decoder isolation.** A separate optimized test compared full decoded dimensions and BGRA bytes for seven EXIF variants of an 8256 × 5504 JPEG, twelve original images from 0.3 through 90.5 MP, eight mixed-format files and five small fixtures. All 32 matched. After warmup, the median of five alternating samples for EXIF 6 fell from 183.04 to 150.77 ms. EXIF 5–8 were 17–19% faster, EXIF 4 about 10% faster. This measures the full decode including orientation. An alternative BGR conversion, a different zeroed allocation strategy and direct writes to uninitialized storage did not justify changing the production path.

**Presentation.** Profiling a seven-file route showed that one 52 MP JPEG took about 22 ms to upload and 30 ms in EndDraw. With immediate presentation the corresponding draw spent about 20 ms on upload and 0.4 ms in EndDraw. These are individual measurements from the investigation. Keep the default viewer synchronized. Variations in refresh waits can outweigh the CPU-side savings.

### Desktop results for 0.1.3

Compared the saved 0.1.2 release executable with 0.1.3 on the same desktop. Each folder ran twice per build, alternating which build went first. Every run used the default 100 ms dwell and checked matching positions and dimensions. Navigation samples exclude opening the first photo. The timing below combines worker wait with CPU submission of the Fit draw. Desktop load, OS caching and display scheduling were uncontrolled. These results describe these runs and cannot establish physical display latency.

| Measurement | 0.1.2 | 0.1.3 |
| --- | ---: | ---: |
| Mixed sizes, 223 JPEGs, 444 transitions per build, median / p95 | 70.44 / 188.27 ms | 35.13 / 59.41 ms |
| Mixed sizes, median private working set while browsing | 309.46 MiB | 378.72 MiB |
| Mixed sizes, highest total working set across the two runs | 679.84 MiB | 776.01 MiB |
| 60 same-size 4K JPEGs, 118 transitions per build, median / p95 | 51.80 / 114.09 ms | 28.00 / 46.19 ms |
| 4K, median private working set while browsing | 131.24 MiB | 159.64 MiB |
| 4K, highest total working set across the two runs | 168.23 MiB | 223.78 MiB |

The 1280 × 845 → 12316 × 4218 transition (068 → 069) illustrates the tradeoff. The big JPEG takes 198.17 MiB of decoded pixels. In the two mixed runs the old worker waited 1040.35 and 180.62 ms. The first reading was an outlier. The new worker waited 0.14 and 0.13 ms. With the draw included, the new times were 70.73 and 59.41 ms. A separate seven-file route at 65 ms dwell still waited 49.10 ms on the forward approach and 115.98 ms on return. Abrupt reversals, short dwell times and pressure can still outrun prediction.

A separate single-file test opened 068 with 069 as its neighbor. At 0.5 s the old and new processes used 21.33 and 219.23 MiB of private working set respectively. At 5 s they used 21.33 and 21.05 MiB, and at 30 s they used 21.13 and 20.91 MiB. The new build spends memory briefly to make a likely next step faster. After expiry, opening the neighbor requires another decode.

The 0.1.3 release completed forward and reverse routes at 0, 65 and 150 ms dwell through both the seven-photo subset and eight synthetic BMP, PNG, TIFF, JPEG and GIF files, including 4352 × 4096 PNG and TIFF frames. Every position matched and hashes of the synthetic files were unchanged. Separate decoder tests cover WebP and ICO. A hidden native window test sent held-key messages at all three settings and verified ordered steps, release and loss of focus. Confirm perceived pacing on a visible display separately.

### Desktop results for 0.1.2

Compared release builds on the Ryzen 7 7700 and RTX 4070 desktop. Both used the same benchmark harness. The baseline used the viewer from `62c85fd`. These are local observations. The hidden window measures submission time and omits normal desktop compositing, so use visible tests for perceived responsiveness.

| Measure | 0.1.1 | 0.1.2 |
| --- | ---: | ---: |
| 4K photo alone, private working set at 30 s | 66.38 MiB | 66.38 MiB |
| Same 4K photo with eligible neighbor, private working set at 0.5 s | 119.11 MiB | 119.11 MiB |
| Same pair, private working set at 10 s | 57.46 MiB | 57.44 MiB |
| 45.4 MP JPEG, EXIF 6, peak total working set | 359.15 MiB | 246.33 MiB |
| Same JPEG, EXIF 1 control, peak total working set | 248.51 MiB | 249.07 MiB |
| 60 same-size 4K photos, median private commit during navigation | 237.05 MiB | 206.40 MiB |
| 4K navigation to Fit submission, median / p95 | 34.07 / 84.30 ms | 34.87 / 81.87 ms |
| 4K redraw at actual pixels, median | 5.54 ms | 5.56 ms |
| Mixed navigation to Fit submission, median / p95 | 46.81 / 138.69 ms | 43.87 / 130.27 ms |
| Mixed folder, peak total working set | 655.93 MiB | 656.24 MiB |

Single-image readings are medians of three fresh processes per case, with staggered starts. The EXIF comparison used copies of the same 8256 × 5504 JPEG with only the orientation tag varied, four fresh runs per build. The 4K folder ran four times per build in alternating order, giving 236 transitions each. The local mixed folder contained 223 photos at test time and ran once per build. Both produced matching dimensions at every position. Navigation metrics exclude the initial open and include both preloaded and on-demand files. The 100 ms schedule replaces a preliminary trial that waited 80 ms *after* drawing and gave slower draws more time to preload.

The strongest saving was the temporary memory needed to rotate a large photo. Idle 4K memory and peak mixed-folder memory were essentially unchanged. Median 4K navigation was 0.80 ms slower in this run. A smaller commit during same-size browsing does not imply an equal reduction in resident memory. Laptop measurements and physical display timing still need separate runs.

## Historical optimization baseline

The following 64 MiB boundary cases describe the older cache. Both neighbors can qualify on 0.1.3 when sufficient memory is available. To reproduce the older comparisons, use the 0.1.1 release build from `62c85fd` as the reference. Run the same cases on desktop and laptop, reporting each machine separately. The local `UltraPXL-Benchmark` collection is outside the repository. Its manifest identifies matching files by SHA-256. Equivalent fixtures can be used if their dimensions, hashes and order are recorded.

### Start with the same 4K photo

Open file 001 in each folder in a fresh viewer process. Use the same maximized window, Fit mode, and power settings. Leave the viewer visible without advancing. Record the highest observed private working set during the first five seconds and readings at 10 and 30 seconds. Repeat three times and compare medians. Periodic samples can miss short allocation peaks.

| Folder | What changes | What to measure |
| --- | --- | --- |
| `01-Single/04 - 8.3 MP` | No neighbor | Cost of the viewer and one 3840 × 2160 photo. Its decoded buffer alone is 31.64 MiB. |
| `02-Preload/A-Below` | Next frame needs 61.66 MiB | Eligible for preloading when the full 64 MiB budget is available. Look for a temporary increase and check again after the four-second expiry. |
| `02-Preload/B-Above` | Next frame needs 65.58 MiB | Exceeds the prediction budget. Compare with the single-photo case to isolate the effect of having a neighbor. |

If the single-photo case stays high, inspect retained CPU and graphics allocations. If only A rises briefly, check cache lifetime and navigation speed before reducing the budget. A higher sample alone does not establish a leak. Repeat the sequence and check for sustained growth.

### Protect inspection and browsing

1. **Inspect detail.** Open the 45.4 MP single-photo case, then repeat with a fine-detail test pattern. Switch from Fit to Ctrl+1, pan across corners, rotate, and return to Fit. Verify the mapping at 100% against decoded pixels. With the device intact, expect no second decode, full upload, or wait for sharpening. Check that copying from Fit retains oriented dimensions and the documented white background for transparency.
2. **Separate temporary peaks.** Compare the same encoded image with EXIF orientation 1 and 6 using controlled fixtures. Measure temporary bytes during orientation and settled memory separately. Verify all eight orientations and compare source hashes before and after viewing.
3. **Browse in order.** Use the 60-photo 4K folder and the mixed folder. Test taps, held arrows, release, and rapid reversals. Record missed photos, input-to-display latency, and idle memory after repeated passes. Report the intentional repeat interval separately from the time to display an accepted step.

Change one thing at a time. Compare with the same baseline using the [measurement protocol](#measurement-protocol). Reject silent detail loss, file changes, skipped photos, or a new delay before full-resolution inspection. Check whether lower private RAM shifts costs into graphics memory, CPU work, or slower navigation.

## First milestone

Run these scenarios with a release build. Use synthetic fixtures or files we have permission to redistribute. Keep personal photo libraries out of source control.

| Scenario | Pass condition |
| --- | --- |
| Launch with a local JPEG in a large folder | The correct oriented picture appears while a controlled directory scan is still blocked. The window accepts input. |
| Drop a transparent PNG | Alpha edges look correct over both canvases. Zoom reaches true 100% without distortion. |
| Launch with a truncated file | The process stays alive, identifies the file, and opens another without a restart. |
| Force A → B → A completions out of order | Only the newest applicable result can change the display. No stale error or quality downgrade appears. |
| Close during an active decode | No callback touches a destroyed window. Workers release files and the process exits. |
| Record a baseline | Capture launch, decode, first visible photo, final detail, peak memory, and settled idle activity. Include build and fixture details. |

## Deterministic core tests

Keep pure gallery, viewport and cache policy cases in `ultrapxl-core`. Test coordination in the desktop crate where the [viewer](../crates/ultrapxl-desktop/src/viewer.rs) and [scheduler](../crates/ultrapxl-desktop/src/runtime/photos.rs) live. The matrix includes proposed cases for future changes. Use controlled clocks, source revisions and completion order where possible.

| Policy | Cases and invariants |
| --- | --- |
| Selection | Empty, single, and large folders. Natural order with numbers, Unicode, and case differences. Boundary keys never select an invalid index. Late listings from a prior folder do nothing. |
| Out-of-order work | Open A₁, request B₂, then A₃. Deliver full A₃, preview A₃, failure B₂, then A₁. Keep full A₃. Repeat with replaced source revision and cancellations. Verify released reservations in the host test. |
| Viewport | Random positive image and viewport dimensions. Fit preserves aspect ratio and bounds. Four quarter-turns restore orientation. Zoom then inverse zoom preserves the anchor within rounding tolerance when unclamped. |
| Cache | Tiny budgets, huge items, duplicate requests, rapid direction changes, pressure while minimized. Stay within admitted reservations, preserve the visible frame, and reconsider deferred work when capacity returns. |
| File safety | Change selection or replace the file during confirmation. A stale request cannot recycle the replacement. Cancellation and failure leave the list intact. |
| Slideshow | Advance a fake clock across pause, resume, end of folder, and all-corrupt input. Never spin or schedule an unbounded retry. |

## Adapter and integration coverage

1. **Images.** Use fixtures for all eight EXIF orientations, odd widths and padded strides, alpha edges, very large dimensions, broken headers, and truncated streams. Compare oriented dimensions and selected pixels to known values. Allow documented tolerances for lossy formats. Check that viewing and rotation preserve file bytes.
2. **Runtime.** Inject a blocked listing, a slow non-cancellable codec, failed uploads, memory pressure, a saturated result queue, and a window close. Check final selection, resource release, no UI blocking, and no late presentation. Repeat quick reversals through a 10,000-entry folder.
3. **Renderer.** Check fit, 100%, zoom, pan, rotation, resizes, and device recreation. Compare geometry first. Use tolerances for sampled colors across GPUs. Verify panning an unchanged image causes no additional decode or full upload.
4. **Windows shell.** Test Explorer paths with spaces, Unicode, long names, removable and unavailable storage. Exercise copy, properties, print cancellation, recycle success, cancellation, and unavailable recycling. Use throwaway test files and a fake shell for routine automated deletion tests.
5. **Interface.** On Windows 10 and 11 x64, test 100%, 150%, and 200% scaling, mixed-DPI monitors, taskbar edges, maximize/restore, drag-resize, Snap, fullscreen, keyboard-only navigation, Narrator, high contrast, and reduced motion. Check every behavior in the [frame contract](interface.md#custom-frame-contract).
6. **Later playback.** Seek repeatedly, change files mid-seek, and exit fullscreen while playing. No stale audio or frames may survive. A photo-only launch must not initialize a playback backend.

## Performance targets

The reference machine has a **Ryzen 7 7700, RTX 4070, 48 GB RAM, and a 2560 × 1440 display at 180 Hz**. Record the actual storage device, Windows build, display scaling, driver, active refresh rate, and power mode. Include a lower-spec integrated-GPU machine before release.

The original goals are ambitious. Start with a fixed local 12 MP JPEG in Fit mode as the proposed reference input. Report large PNG, 48 MP photo, animation, removable storage, and network cases separately. Do not average them together.

| Metric | Initial target | Definition |
| --- | --- | --- |
| Cold launch | Under 150 ms | Process creation to first presented frame containing the selected image after a documented cold start. Record whether a preview was used. |
| Warm launch | Under 50 ms | Same endpoints in a fresh process with warmed file and OS caches. |
| Preloaded navigation | Under 16 ms | Accepted navigation input to first presented frame of the new, GPU-ready photo. Report CPU-cache hits and misses separately. |
| Pan and zoom | Aim for display refresh | At 180 Hz one refresh is about 5.56 ms. Measure frame intervals and missed refreshes during sustained interaction. |
| Static idle | Near-zero CPU | After work settles, observe 60 seconds of a static image. No continuous rendering or polling loop. |
| Memory | Explore under 25 MiB base | Report empty-window private memory separately from decoded buffers, peak working set, and graphics allocations. Flag sustained growth after repeated cycles. |
| Binary size | Explore under 10 MB | Record the optimized executable and separately the total runtime payload. Reassess after codec selection. |

### Measurement protocol

- Use an external launch timestamp and presentation tracing where available. Keep internal markers for window creation, header read, decode completion, GPU upload, and presentation. Record a second timestamp for the required final detail. An empty canvas never counts. Label a CPU-side present submission as a proxy if true display timing is unavailable.
- Record fixture dimensions, file size, format, folder count, cache state, and code revision. Report first-run setup separately. For cold runs document how cold conditions were established. If unknown, label the run uncontrolled.
- Use at least 30 warm launches and 100 cached transitions for an initial comparison. Report sample count, median, p95, and worst case. List individual cold runs when samples are sparse. Investigate long pauses even if the median passes.
- Compare to the classic Windows viewer and Microsoft Photos where installed under equivalent conditions. Keep metrics local and opt-in. Avoid file paths and user image data in shared results.

## Automation

Run formatting, Clippy, workspace tests, and a release build on Windows for each change. Run portable core tests separately. Inspect the Cargo dependency graph for forbidden edges and keep the core free of native dependencies. Use controlled hardware for performance comparisons. Shared CI timings can flag trends but cannot certify 180 Hz performance.

Reject a change that risks file loss, shows obsolete content, blocks the window on I/O, or leaks resources under repeated navigation. Review timing and size targets against recorded baselines before turning them into hard release limits.

## Quick Edit in the Windows app

Test a portrait HEVC MOV whose video stream appears in several FFmpeg track reference groups. Quick Edit should recognize a single 1080 × 1920 video from the 1920 × 1080 source with a −90° display matrix. Check that cover art stays separate and that repeated audio and subtitle streams appear once in input index order. The HDR export restriction still applies.

In a comparison with Preview 12, 11 grouped HLG MOV files failed the dimensions check while an HLG MP4 and an SDR MP4 opened. Preview 13 opened all 13 and generated a portrait preview and a ten-frame timeline for each. Separate generated samples included a PQ MP4, a rotated SDR MOV, AVI, WebM, MKV, M4V, TS, M2TS, audio files and still images. These checks cover opening and orientation. They do not establish HDR color fidelity after re-encoding.

Run [Test-Editor.ps1](../tools/Test-Editor.ps1) with the [development setup](../CONTRIBUTING.md). The test uses a temporary profile, generates silent media, drives native controls, saves and reopens projects and compares original file hashes. Use `-PhotoOnly` for the photo path without a playback runtime. For the extra encoder checks run `cargo test --release --locked -p ultrapxl-desktop -- --ignored editor:: --test-threads=1` with FFmpeg installed beside the release build under `video`.

In a separate native dialog check, a 960 × 540 pattern with exposure, crop and an arrow exported as a 658 × 317 PNG. The compression test reported 15.3 KiB and the exported copy was 15,687 bytes. A 1.25–3.75 second selection with a brightness change produced 1280 × 720 H.264 with stereo AAC at 48 kHz. The container reported 2.52 seconds including stream timing offsets. The same selection with +0.25 dB gain exported to 2.50 seconds of stereo FLAC. All three files decoded and their originals retained identical SHA-256 hashes. These checks cover file output and timing. The silent UI fixtures do not measure listening quality.

A release run opened and closed the photo editor 12 times in one hidden viewer. After closes 2, 6 and 12 the process held 217 handles, 17 GDI objects and 18 USER objects. Working set at those samples was 22.1, 22.2 and 22.2 MiB. Two idle intervals of 1.1 seconds registered no extra process CPU time at the sample precision. A separate video check sent 66 drag updates with a reversal, sampled the preview every third update and observed 17 distinct frames before releasing the pointer. Playback of the silent preview started and stopped without closing the main player. These are short local checks on small generated sources.

### Editor layout and interaction

The `native_editor_layout_keeps_actions_and_controls_reachable` test opens hidden native dialogs for all three media types at 7, 8 and 9 points. It checks for control overlaps and clipping, verifies the draggable title area and header hit testing, then seeks to the center of each timeline. The crop tests cover all eight resize handles, the opposite anchors, bounds, aspect locking, moving and enlarging a saved crop, exact pixel entry and conversion through every combination of quarter turns and flips.

At 125% scaling on a Windows desktop the updated editor measured 1328 × 830. Release checks covered undo, redo, hold-to-compare with Space, the system color picker, a square crop, the export review and playback of short silent video and audio previews. Seven stationary points remained stable across 1,560 samples during dark-theme timeline, slider and crop drags and a second video pass in light mode. The video timeline produced 14 distinct preview frames in the dark pass and 10 in the light pass. These are sampled changes during a drag, not playback frame rates. The automated layout check does not simulate moving across physical monitors with different scaling.

In an isolated eight-cycle photo editor run, closes 2, 5 and 8 returned to 249 process handles, 17 GDI objects and 21 USER objects. Working set after each close was 27.18, 27.25 and 27.27 MiB respectively. Both exposure drags registered 40 distinct values. Run drag checks separately from other native dialog tests because another window can interrupt mouse capture.

### Adjustable crop frame

In the Windows release dialog, a 960 × 540 PNG and a 1280 × 720 silent MP4 opened with their full frame selected. The checks resized from a corner, moved the selection, undid and redid the move, applied it and expanded it again. After clearing the crop, they set a square ratio, resized from the top edge, cancelled a drag with Esc and applied with Enter. Closing and reopening each saved project restored the selected source coordinates. Neither source hash changed.

The 469 × 469 photo export matched every RGB pixel in the selected source region. The video crop measured 625 × 625, with the H.264 encoder path adding one column and row of padding for a 626 × 626 output. The exported video decoded successfully. A separate light-theme drag check sampled 313 video frames and 270 photo frames from the editor window. Seven fixed background points stayed unchanged throughout the drags.

### Quick Edit redraw checks

The `editor_keeps_its_surface_during_native_control_updates` test exercises a nested background erase, partial presentation and full print on a hidden native dialog. For a live check, drag the playhead, brightness and crop in a video, exposure in a photo, and the playhead and gain in an audio track. Reverse the drag and check that the surrounding panels and labels stay visible while the preview updates.

Before the tool rail redesign, in a 1240 × 798 Windows release dialog, repeated sampling of seven stationary pixels during the original video timeline and brightness drags detected background changes in 164 of 345 and 144 of 277 samples respectively. With buffered painting, none of 5,242 samples across the six dark-theme cases or 2,164 samples in the two light-theme video cases changed at those points. The video preview continued updating during both timeline tests. Sampling does not cover every frame or every display driver.

The editor holds one extra memory DC and one compatible bitmap while open, roughly 3.8 MiB of pixel storage at this size and 32 bits per pixel. An eight-cycle photo check saw 23 GDI objects while open, up from 21. After closes 2, 5 and 8 the process returned to 17 GDI objects, 18 USER objects and 224 handles. Two identical 78-message photo slider sequences took 3.17 and 3.38 seconds before the change and 2.80 and 2.85 seconds after, including 8 ms waits between synchronous input messages. These timings include other machine activity and are not display latency measurements.

## Quick Edit audio and video exports

Follow [Quick Edit setup](../CONTRIBUTING.md#quick-edit-setup) with a full FFmpeg build. The [integration test](../crates/ultrapxl-desktop/src/editor/av/tests.rs) uses `video\ffmpeg.exe` beside the test executable or `target\video-tools\ffmpeg.exe` in a development checkout. The generated picture, silent video and audio sweep stay in temporary files or pipes. The test never sends the sweep to an audio device.

```powershell
cargo test --locked -p ultrapxl-desktop editor::av::tests
cargo test --locked -p ultrapxl-desktop silent_av_exports -- --ignored --nocapture
```

On a Windows x64 run with FFmpeg `N-130505-g065ec55e1`, MP4 stream copy preserved the H.264 packet payloads byte for byte. MKV remux and trim kept both audio tracks and a subtitle track. Removing the middle second of a three-second movie, cropping, turning, flipping, adjusting color and setting 125% speed produced a 96 × 128 result within 120 ms of the expected 1.6 seconds. The test also generated animated WebP, GIF, a PNG still and short playable previews.

The software encoder comparison used the first 12 frames of a 192 × 128, 24 fps H.264 test pattern. PSNR used all bytes of the decoded eight-bit YUV 4:2:0 planes against the same source frames. These values describe this one synthetic clip and build. They do not predict quality rankings across other material, bitrates or hardware encoders.

| Encoder | Container | YUV PSNR |
| --- | --- | ---: |
| H.264 | MP4 | 44.92 dB |
| HEVC | MP4 | 44.25 dB |
| AV1 | MP4 | 43.79 dB |
| VP9 | WebM | 45.41 dB |
| ProRes HQ | MOV | 41.62 dB |
| FFV1 | MKV | Exact match |

For a 48 kHz mono FLAC sweep, WAV trim and removal matched the selected source samples exactly after decoding to signed 32-bit PCM. The first half-second also matched exactly after ALAC, floating-point WAV and PCM AIFF export. MP3, AAC, M4A AAC, Vorbis and Opus decoded with the expected peak range. Other checks covered 44.1 kHz stereo conversion with dither, a normalized FLAC with fades, gain, limiting and attached artwork, audio extraction, blocked source overwrite, malformed input and cancelling a running FFmpeg child.

**Preview playback.** A silent 210.98-second Opus fixture reproduced a stationary time field at 128.133 seconds during playback. With playback position updates enabled, the field advanced to the selection end at 131.862 seconds. Hidden Quick Edit sessions with Opus and MP4 also checked stop, continuation, replay, crossing a removed range at double speed and starting inside a cut. At half speed, six seconds of playback advanced the source from 5.25 to 8.25 seconds. These checks verified the time field and selection bounds. They did not measure audiovisual synchronization on an external display.

**HDR editing.** A Windows x64 run with the same FFmpeg build decoded 78 short outputs, including three playable previews. Inputs included 11 portrait HEVC Dolby Vision 8.4 MOV clips, an 8-bit HLG MP4, a tagged PQ fixture and additional MOV, MP4, M4V, MKV, WebM, TS and M2TS inputs. The checks covered resize, crop, rotation and color adjustment. Re-encoded HDR movies retained the original BT.2020 HLG or PQ signal at 10 bits across HEVC, H.264 High 10, AV1, VP9, ProRes HQ and FFV1. Explicit SDR conversion produced BT.709 movies, GIF, animated WebP and PNG exports. A separate odd-sized crop and turn produced 1754 × 932 HEVC in both HLG and SDR with AAC audio.

On this system, HEVC and AV1 started with NVENC. H.264 High 10 used software when NVENC was requested. The hardware check encodes a blank frame before review and export. A later device failure can still interrupt a job. Quick Edit checks the temporary movie's reported color format before publishing an HDR conversion. MP4 and MKV stream copies of a Dolby Vision 8.4 sample retained a readable configuration record. A MOV copy lost the record. Re-encoding discarded Dolby Vision enhancements.

**Limits.** These tests check decodability, precision and signaling. They do not establish display accuracy, dynamic metadata fidelity or compatibility with every player. Converting 8-bit HLG to 10 bits cannot restore missing detail. Tone mapping uses a fixed peak and needs FFmpeg with zscale, tonemap and sidedata filters. Untagged HDR cannot be reliably identified. Stream-copy trims can retain material outside the selection at keyframe or packet boundaries. Use precise encoding for private cuts. Removing an interior section joins the first audio track. Timing changes can omit incompatible subtitles. Frame stepping based on nominal frame rate is approximate for variable-rate sources.
