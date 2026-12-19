# Color management

[Project home](../README.md) · [Architecture](architecture.md) · [Verification](verification.md)

## What the viewer does today

At 100% zoom one decoded pixel maps to one physical screen pixel. That guarantees geometry. Color can still differ from a profile-aware editor.

- The [image contract](../crates/ultrapxl-image/src/lib.rs) carries dimensions and premultiplied BGRA8 pixels. It carries no color profile. Individual codecs may already have converted their output.
- The Rust [PNG](../crates/ultrapxl-image/src/png.rs) and [APNG](../crates/ultrapxl-image/src/animation.rs) paths skip embedded `iCCP` chunks. The [WIC adapter](../crates/ultrapxl-image/src/wic.rs) requests a pixel format without explicitly transforming between color profiles.
- The [renderer](../crates/ultrapxl-desktop/src/render.rs) uploads these bytes to a Direct2D bitmap without selecting a monitor profile. Windows display processing may still affect the result. UltraPXL makes no claim of end-to-end ICC accuracy, HDR fidelity or printer proofing.

## Proposed first step for SDR photos

1. Start with tagged RGB JPEG and PNG. Identify the color space of the pixels each decoder actually returns. Read bounded profile metadata on a worker using [WIC frame color contexts](https://learn.microsoft.com/en-us/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframedecode-getcolorcontexts) or the codec equivalent. For untagged RGB without other color hints, document an sRGB assumption. Report invalid profiles and keep the photo viewable.
2. Prototype a [WIC color transform](https://learn.microsoft.com/en-us/windows/win32/api/wincodec/nf-wincodec-iwiccolortransform-initialize) from the decoded color space to sRGB. Preserve alpha and transform straight color before premultiplying. Skip identity conversions. An 8-bit sRGB intermediate limits gamut and precision. Track source precision separately for future wide-gamut work.
3. Follow [Windows Advanced Color guidance](https://learn.microsoft.com/en-us/windows/win32/wcs/advanced-color-icc-profiles). With automatic color management active, submit sRGB and let Windows map it to the display. On a conventional SDR desktop, evaluate a [Direct2D color management effect](https://learn.microsoft.com/en-us/windows/win32/direct2d/color-management) for the monitor profile. Test a CPU alternative for the window-target fallback. Never apply the display transform twice.
4. Keep monitor-specific corrections out of source files, reusable CPU frames, clipboard and print data. Refresh the display transform when the window changes monitors, the active profile changes or the graphics device resets. Include transform policy in cache identity.

## Verification before enabling it

- Compare tagged sRGB, Display P3 and Adobe RGB patches representing the same in-gamut colors against an independent reference transform with the same rendering intent. Set channel tolerances before testing. Include ICC v2 and v4 cases from the [International Color Consortium test](https://www.color.org/version4html/).
- Check transparent edges, grayscale, invalid or missing profiles, EXIF rotations, thumbnails and animation frames. Verify unchanged dimensions, alpha and file bytes. Confirm that identity conversions preserve decoded pixels.
- Check both renderers at Fit and 100% while moving between differently profiled displays. Test automatic color management on and off. GPU readback alone cannot establish final display accuracy.
- Compare release builds on identical tagged and untagged folders. Record first draw, navigation p95, inspection latency, CPU and graphics memory, and any extra allocations. Keep [ordered navigation and full-resolution inspection](product.md#image-fidelity-and-efficiency) intact.
