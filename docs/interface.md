# Interface and interaction

[Project home](../README.md) · [Product](product.md) · [Architecture](architecture.md) · [Verification](verification.md)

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
| Left / Right | Previous / next file |
| Home / End | First / last file |
| Wheel / Ctrl+wheel | Zoom at pointer / navigate. Offer a preference to swap them. |
| Drag with left button | Pan when zoomed. Stop at the image bounds and center any axis smaller than the canvas. |
| Ctrl+Plus / Ctrl+Minus | Zoom in / out around the canvas center |
| Ctrl+0 / Ctrl+1 | Fit / actual pixels |
| Ctrl+R / Ctrl+Shift+R | Rotate clockwise / counterclockwise in the viewer |
| F11 or double-click canvas | Toggle fullscreen |
| F5 / Space | Start slideshow / pause or resume an active slideshow |
| Ctrl+O / Ctrl+P | Open / print |
| Ctrl+C / Ctrl+Shift+C | Copy oriented image / copy full path |
| Alt+Enter | File properties |
| Delete | Confirm move to Recycle Bin |
| Escape | Dismiss the topmost popup, stop slideshow, or leave fullscreen, in that order. In a normal window leave it open. |
| Tab / Shift+Tab | Move focus forward / backward. Enter or Space activates a focused button. |

Focused controls take precedence over viewer shortcuts. Menus, pointer actions, and keys share command availability. Custom controls expose names, roles, state, and actions to Windows accessibility tools. Every action has a keyboard route.

## State transitions

- **Empty.** Offer Open and drag-and-drop. Hide unavailable metadata and disable commands that require an image.
- **Opening.** Start immediately. Show progress only if a delay becomes perceptible. Keep it unobtrusive and indeterminate unless actual progress is known. During navigation, label any retained image correctly and indicate the pending target separately.
- **Ready.** A new photo starts in Fit. At the cursor, zoom preserves the same source point unless clamped at an edge. A preview upgrade preserves the transform. Keep an indicator while the current zoom still needs more detail.
- **Error.** Show the attempted filename, reason, and available recovery actions inline. Do not show a modal dialog for every damaged image during navigation.
- **Fullscreen.** Remove window chrome and use the entire display. Overlay controls appear on input and hide after inactivity. Keep them visible during keyboard focus, active dragging, or an open menu. Restore the preceding placement and view mode on exit.
- **Video, later.** Keep folder position and navigation. Replace photo-specific controls with a seek bar, elapsed time, duration, play/pause, volume, and fullscreen. Keep file navigation distinct from seeking.

## Design review

Review a narrow portrait like the original reference, a panorama, a small transparent icon, an extreme filename, and an empty or failed folder. Test at the minimum width and maximized at 2560 × 1440. The photo should remain the visual focus, every action reachable, and the controls stable while browsing.
