# Color management

[Project home](../README.md) · [Architecture](architecture.md) · [Verification](verification.md)

## SDR behavior in 0.1.15

The renderer receives oriented, premultiplied 8-bit BGRA pixels in an sRGB working space. Some [large opaque frames](architecture.md#decoding-engine) retain their grayscale or color samples in RAM. Upload expands those samples to BGRA with alpha 255 before the monitor transform. At 100% zoom one decoded pixel maps to one physical screen pixel. A display transform can change that pixel’s color while preserving its position.

### Source profiles

- The [embedded profile reader](../crates/ultrapxl-image/src/color/embedded.rs) scans up to 8 MiB of JPEG, PNG or WebP headers. It accepts RGB ICC data up to 4 MiB and checks split JPEG profiles and compressed PNG profile data. [Animation decoding](../crates/ultrapxl-image/src/animation.rs) also uses the source profile for APNG and animated WebP.
- The [transform](../crates/ultrapxl-image/src/color.rs) uses relative colorimetric intent. It skips recognized sRGB identity profiles, converts straight color in bounded blocks and restores premultiplied alpha. Very low alpha can limit precision. Unsupported profiles leave the default appearance usable. The information panel reports profile status for JPEG, PNG, WebP and PSD.
- A [Photoshop composite](../crates/ultrapxl-image/src/still/psd.rs) can carry RGB or CMYK profile data. Unprofiled or unsupported CMYK uses an approximate conversion. An extra channel is treated as merged transparency only when the layer record declares it.
- The standard HEIF path requests SDR sRGB from heifer, allowing a fallback to coded color. JPEG XL, WIC-only formats and RAW have codec-specific conversions. The viewer cannot guarantee that every color tag in these formats is honored. The camera JPEG preview can have different processing from LibRaw’s developed pixels.
- The static 16-bit PNG path uses both bytes of each sample. It premultiplies by the original alpha before rounding to BGRA8. Supported embedded RGB profiles are applied to this 8-bit frame. This improves rounding on ramps and transparent pixels. The display and clipboard still use 8-bit channels.
- The accelerated AVIF path accepts opaque 10-bit images with explicit BT.709 PQ, BT.2020 PQ or BT.2020 HLG tags and no ICC profile. For BT.709 PQ at 131,072 pixels or more, a 1 MiB table pairs each code with the brightest channel. Smaller frames use direct conversion. For BT.2020 the decoder converts primaries in linear light. HLG also requires a luminance-dependent display transfer. The SDR curve uses 203 cd/m² reference white and the content peak, mastering peak or measured maximum, in that order. Other profiles stay on the standard path. HDR highlights are compressed for SDR. The file stays intact.
- For camera RAW, the bundled LibRaw path reconstructs missing color samples where needed, uses valid camera white balance when available and retains LibRaw’s default brightness processing. It outputs an 8-bit image with an sRGB transfer curve. This is a display interpretation of the sensor readings. A camera JPEG can use a different crop, sharpening and tone curve. Disabling camera previews affects only the wait before the developed image appears.

### Display profile

The [display worker](../crates/ultrapxl-desktop/src/render/display.rs) queries the window’s monitor at startup, on a monitor move and after display or settings changes. It reads the default [Windows device profile](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-geticmprofilew) off the UI thread. While a new lookup is pending, a previous transform or sRGB may be visible briefly. A late reply for a different monitor cannot overwrite the current selection.

Windows normally [exposes sRGB or no custom profile with Advanced Color active](https://learn.microsoft.com/en-us/windows/win32/wcs/advanced-color-icc-profiles). In that case the system handles display mapping. When a supported non-sRGB SDR profile is returned, the renderer converts visible tiles and thumbnails during upload and invalidates them on a profile change. Custom profiles add work during painting. The CPU photo, clipboard and print data stay independent of monitor-specific corrections.

This path clips colors outside the SDR working space. HDR output, wide-gamut intermediates, soft proofing and printer profile selection remain outside this preview.

## Checks for changes

- Compare tagged sRGB, Display P3 and Adobe RGB patches representing the same in-gamut colors against an independent reference transform with the same rendering intent. Set channel tolerances before testing. Include ICC v2 and v4 cases from the [International Color Consortium test](https://www.color.org/version4html/).
- Check transparent edges, grayscale, invalid or missing profiles, EXIF rotations, thumbnails and animation frames. Verify unchanged dimensions, alpha and file bytes. Confirm that identity conversions preserve decoded pixels.
- Check both renderers at Fit and 100% while moving between differently profiled displays. Test automatic color management on and off. GPU readback alone cannot establish final display accuracy.
- Compare release builds on identical tagged and untagged folders. Record first draw, navigation p95, inspection latency, CPU and graphics memory, and any extra allocations. Keep [ordered navigation and full-resolution inspection](product.md#image-fidelity-and-efficiency) intact.
