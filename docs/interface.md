# Interface and interaction

[Project home](../README.md) · [Product](product.md) · [Architecture](architecture.md) · [Verification](verification.md)

For the controls available in 0.1.16, see [input defaults](#input-defaults). The layout, frame contract, appearance and design review describe design goals. Accessibility, high contrast, Snap and multi-monitor behavior still need validation.

**Agreed direction.** A modern, minimalist custom Windows frame around the photograph. Keep the classic viewer's centered controls and direct access to common actions. Preserve normal Windows behavior.

**Proposed design.** Use a compact title bar, a neutral canvas, and a floating control group in a narrow bottom area. In windowed Fit mode, reserve control space so the bottom of the photo stays visible. No permanent sidebar, library, thumbnail strip, or menu ribbon.

## Windowed layout

```text
+-----------------------------------------------------------------------+
| [mark]  Coast_012.jpg - UltraPXL                       ...   _  []  X |
|-----------------------------------------------------------------------|
|                                                                       |
|                  +---------------------------------+                  |
|                  |                                 |                  |
|                  |          Oriented image         |                  |
|                  |                                 |                  |
|                  +---------------------------------+                  |
|                                                                       |
|         [ -  Fit  + | <  Slideshow  > | CCW  CW | Full | Bin ]        |
| 12 / 158                                           4096 x 2160   JPEG |
+-----------------------------------------------------------------------+
```

The diagram uses text in place of icons. Show the real zoom percentage in manual mode. The center zoom control offers Fit and 100%. Previous and Next remain at fixed positions as metadata changes. Keep destructive actions apart from navigation.

| Region | Behavior |
| --- | --- |
| Title bar | Show the filename and app name. Truncate the middle of long names to retain the extension. Use the empty area for dragging. The overflow menu exposes Open, file operations, slideshow, appearance, shortcuts, and settings. |
| Canvas | Center the oriented image. Preserve aspect ratio. Give transparent content a neutral background and offer a checkerboard. No transition, fade, or forced delay between files. |
| Toolbar | Use vector icons with tooltips, explicit accessible names, focus indicators, and disabled states. Keep zoom, navigation, slideshow, rotate, fullscreen, and recycle within reach. |
| Status | Position at left. Oriented pixel dimensions, format, and optionally file size at right. Hide unknown values. File details must never delay a first frame. |
| Compact width | Drop optional metadata first. Move secondary actions into overflow before controls overlap. Keep Previous, Next, zoom, and overflow reachable at the minimum supported width. |

### Custom frame contract

Preserve drag, edge and corner resize, double-click title bar to maximize or restore, system menu, Alt+Space, Alt+F4, task switching, and keyboard snapping. Distinguish caption, buttons, client area, and resize hit targets. Verify maximize respects the taskbar and Snap Layouts work on supported Windows 11 configurations. Use system-provided corners and shadows where available.

Scale controls and hit areas per monitor. At 100% zoom, one source pixel maps to one physical display pixel even when Windows scales controls to 150%. Recompute the layout when switching monitors. Keep the point under inspection visible.

### Appearance

Start with opaque surfaces and follow the system theme. Offer manual dark and light modes. The palette below is a design starting point. Use system colors in high contrast. Keep status and focus legible over every canvas color.

| Role | Dark | Light |
| --- | --- | --- |
| Canvas | `#161616` | `#F3F4F6` |
| Title bar | `#1C1C1C` | `#FAFAFA` |
| Toolbar | `#292929` | `#FFFFFF` |
| Primary text | `#F5F5F5` | `#171717` |
| Secondary text | `#B3B3B3` | `#4B5563` |
| Focus and active state | `#60A5FA` | `#1D4ED8` |

Show a keyboard focus outline and distinguish errors with text and icons. Respect reduced motion. Optional hover effects must never block the command. Defer blur, glass, custom colors, and other effects until measured on integrated graphics.

## Input defaults

| Input | Command |
| --- | --- |
| Ctrl+O or drop a file | Open an image. Only the first file in a drop is used. |
| Left / Right or Page Up / Page Down | Previous / next file |
| Home / End | First / last file |
| Wheel / Ctrl+wheel | Zoom at pointer / navigate. **Wheel changes images** reverses the two actions. |
| Drag with left button | Pan when zoomed |
| Plus / Minus | Zoom in / out around the canvas center |
| Ctrl+0 / Ctrl+1 | Fit / actual pixels |
| Ctrl+R / Ctrl+Shift+R | Rotate clockwise / counterclockwise in the viewer |
| F11 or double-click canvas | Toggle fullscreen |
| F5 or Space | Start or stop slideshow. The timer defaults to 3.5 seconds and waits while an image loads. Set it between 250 and 600,000 ms. Starting from the last file returns to the first. Optional looping stops after a full run of failed selections. |
| Ctrl+, | Open Settings. Change the sort order, viewing preferences and shortcuts. Save to apply. |
| A / . | Pause, resume or replay / advance one frame and remain paused |
| C | Pin the displayed snapshot on the left, then browse on the right. Press again to unpin. |
| P / H | Toggle the pixel readout on either pane / toggle the current RGB and luma histogram |
| Ctrl+Page Up / Down | Previous / next page or embedded icon |
| Tab / Shift+Tab | Focus the next / previous enabled control. Enter or Space activates it. Escape clears focus. |
| I | Toggle the information panel. Scroll with the wheel over the panel and click × to close. |
| T | Toggle the responsive thumbnail strip. Click a tile or use the wheel over the strip. The strip and information panel appear in windowed mode. |
| B / Ctrl+T | Toggle the checkerboard behind transparent pixels / toggle always on top |
| Ctrl+P | Open the native print dialog for the current frame |
| Ctrl+E / F2 | Show in folder / reload |
| Ctrl+C / Ctrl+Shift+C | Copy oriented image / copy full path |
| Alt+Enter | File properties |
| Delete | Confirm a request to recycle a local file. See [file handling](../README.md#files-and-settings). |
| Escape | Stop slideshow, then leave fullscreen on the next press if needed |
| F1 | Show shortcut help |
| Right-click, Menu key or Shift+F10 | Open the menu for Reload file, Show in folder, theme and input preferences |

See [key mappings](../crates/ultrapxl-desktop/src/commands/shortcuts.rs) and [action handlers](../crates/ultrapxl-desktop/src/window/actions.rs). Focused buttons have an outline and an accessible name. The frame uses Windows high-contrast colors when enabled. Check keyboard, Narrator and Snap behavior on the intended Windows configuration.

The [settings dialog](../crates/ultrapxl-desktop/src/settings.rs) supports 21 editable actions with Ctrl and Shift modifiers. Duplicate assignments are rejected. Reset shortcuts restores the default bindings. The arrows, Page Up and Page Down, Home and End, + and −, Space, Escape, Delete, Alt+Enter, F1 and menu keys remain fixed.

### Continuous browsing

**Implemented in 0.1.3.** Use Left / Right or Page Up / Page Down for a single step. When Windows starts repeating a held key, UltraPXL advances in order on its own timer. Right-click or open the title-bar menu and choose **Speed when holding arrow keys**. Fast (65 ms) is the default. Medium (100 ms) and Slow (150 ms) give each image more time. The setting persists on normal close and has no effect on individual taps, clicks or slideshow timing.

The time is a minimum after the first successful draw of each image or error. Decode, drawing and timer delays can extend it. The viewer never skips a photo to catch up. Releasing the key, minimizing, opening a menu or losing focus cancels the repeat timer. A step already requested can finish. Discrete presses remain queued in order until each gets its own draw.

In 0.1.4 a keyboard step with a photo on screen arms a 75 ms progress timer. The next photo or error can appear immediately. On slower loads, UltraPXL indicates the pending file while retaining the previous picture. Redraws for other reasons, such as window resizing, can show progress earlier. Until the selection matches the displayed photo, image operations such as Copy and Delete remain disabled.

### Zooming back to Fit

**Implemented in 0.1.2.** Zoom-out stops at Fit for the wheel, keyboard, and toolbar. When a step reaches or passes Fit, the image recenters and follows subsequent resizes. The minus button becomes disabled. Further zoom-out input leaves the image stationary. A small image that fits at native size stops at 100%. Ctrl+0 returns to Fit. Ctrl+1 explicitly selects actual pixels, which stays at 100% when the window shrinks.

For example, a 4000 × 2000 photo fits an 800 × 600 canvas at 20%. Scrolling out from 100% stops at 20%. Rotating the photo while in Fit recalculates the scale to 15%. [Viewport tests](../crates/ultrapxl-core/tests/viewport.rs) cover portraits, small icons, and panoramas.

## Intended state transitions

- **Empty.** Offer Open and drag-and-drop. Hide unavailable metadata and disable commands that require an image.
- **Opening.** Start immediately. Show progress only if a delay becomes perceptible. Keep it unobtrusive and indeterminate unless actual progress is known. During navigation, label any retained image correctly and indicate the pending target separately.
- **Ready.** A new photo starts in Fit with the whole oriented image visible and full detail available. Ctrl+1 switches directly to actual pixels. Wheel zoom keeps the same source point under the cursor unless clamped at an edge. Panning across the photo should reveal detail immediately, without a blurry intermediate image or a loading flash.
- **Camera preview.** With **RAW camera previews** enabled (the default), a RAW with an embedded JPEG can show a labeled temporary view. Clear this setting to wait for the full image on the next selection. The thumbnail strip can still use camera JPEGs. The previous picture may stay visible until the preview or developed frame arrives. A drawn preview lets you move to the next file. Image operations and slideshow advancement wait for the developed frame.
- **Error.** Show the attempted filename, reason, and available recovery actions inline. Do not show a modal dialog for every damaged image during navigation.
- **Fullscreen.** Remove window chrome and use the entire display. Overlay controls appear on input and hide after inactivity. Keep them visible during keyboard focus, active dragging, or an open menu. Restore the preceding placement and view mode on exit.
- **Video, later.** Keep folder position and navigation. Replace photo-specific controls with a seek bar, elapsed time, duration, play/pause, volume, and fullscreen. Keep file navigation distinct from seeking.

## Design review

Review a narrow portrait like the original reference, a panorama, a small transparent icon, an extreme filename, and an empty or failed folder. Test at the minimum width and maximized at 2560 × 1440. The photo should remain the visual focus, every action reachable, and the controls stable while browsing.
