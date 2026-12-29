# Color management

[Project home](../README.md) · [Architecture](architecture.md) · [Verification](verification.md)

## SDR behavior in 0.1.16

The renderer receives oriented, premultiplied 8-bit BGRA pixels in an sRGB working space. Some [large opaque frames](architecture.md#decoding-engine) retain their grayscale or color samples in RAM. Upload expands those samples to BGRA with alpha 255 before the monitor transform. At 100% zoom one decoded pixel maps to one physical screen pixel. A display transform can change that pixel’s color while preserving its position.

### Source profiles

- The [embedded profile reader](../crates/ultrapxl-image/src/color/embedded.rs) scans up to 8 MiB of JPEG, PNG or WebP headers. It accepts RGB ICC data up to 4 MiB and checks split JPEG profiles and compressed PNG profile data. [Animation decoding](../crates/ultrapxl-image/src/animation.rs) also uses the source profile for APNG and animated WebP.
- The [transform](../crates/ultrapxl-image/src/color.rs) uses relative colorimetric intent. It skips recognized sRGB identity profiles, converts straight color in bounded blocks and restores premultiplied alpha. Very low alpha can limit precision. Unsupported profiles leave the default appearance usable. The information panel reports profile status for JPEG, PNG, WebP and PSD.
- A [Photoshop composite](../crates/ultrapxl-image/src/still/psd.rs) can carry RGB or CMYK profile data. Unprofiled or unsupported CMYK uses an approximate conversion. An extra channel is treated as merged transparency only when the layer record declares it.
- The standard HEIF path requests SDR sRGB from heifer, allowing a fallback to coded color. JPEG XL, WIC-only formats and RAW have codec-specific conversions. The viewer cannot guarantee that every color tag in these formats is honored. The camera JPEG preview can have different processing from LibRaw’s developed pixels.
- The static 16-bit PNG path uses both bytes of each sample. It premultiplies by the original alpha before rounding to BGRA8. Supported embedded RGB profiles are applied to this 8-bit frame. This improves rounding on ramps and transparent pixels. The display and clipboard still use 8-bit channels.
- The accelerated AVIF path accepts opaque 10-bit images with explicit BT.709 PQ, BT.2020 PQ or BT.2020 HLG tags and no ICC profile. For BT.709 PQ at 131,072 pixels or more, a 1 MiB table pairs each code with the brightest channel. Smaller frames use direct conversion. For BT.2020 the decoder converts primaries in linear light. HLG also requires a luminance-dependent display transfer. The SDR curve uses 203 cd/m² reference white and the content peak, mastering peak or measured maximum, in that order. Other profiles stay on the standard path. HDR highlights are compressed for SDR. The file stays intact.
- For camera RAW, the bundled LibRaw path reconstructs missing color samples where needed, uses valid camera white balance when available and retains LibRaw’s default brightness processing. It outputs an 8-bit image with an sRGB transfer curve. This is a display interpretation of the sensor readings. A camera JPEG can use a different crop, sharpening and tone curve. Disabling camera previews affects only the wait before the developed image appears.

### Floating-point images

The [Radiance and OpenEXR decoders](../crates/ultrapxl-image/src/still.rs) assume scene-linear RGB with sRGB primaries. They map 1.0 to display white, clip samples outside the SDR range and apply the sRGB transfer curve. There is no automatic exposure adjustment. Highlights above white and colors in other primaries may look different from a dedicated HDR viewer.

- Radiance support covers RGBE files with a `#?RADIANCE` header.
- OpenEXR displays the first non-deep RGB or RGBA layer at its display-window dimensions. Color values are assumed to be associated with alpha. The viewer undoes that association before encoding the color and then premultiplies for display. Alpha stays linear.
- The floating-point source buffer is limited to 512 MiB. The working frame and decoder scratch space are additional allocations.

### Animated AVIF

The [animation worker](../crates/ultrapxl-image/src/animation.rs) streams frames in presentation order and converts 8-bit coded RGB and alpha to premultiplied BGRA. It supports ordinary SDR sequences. When a primary still carries a detected ICC profile, unsupported color tags, rotation, mirroring or a clean aperture, the viewer retains that still. Track-specific color corrections and high-bit-depth playback remain unsupported. The HDR still conversion above applies to primary still images.

### Display profile

The [display worker](../crates/ultrapxl-desktop/src/render/display.rs) queries the window’s monitor at startup, on a monitor move and after display or settings changes. It reads the default [Windows device profile](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-geticmprofilew) off the UI thread. While a new lookup is pending, a previous transform or sRGB may be visible briefly. A late reply for a different monitor cannot overwrite the current selection.

Windows normally [exposes sRGB or no custom profile with Advanced Color active](https://learn.microsoft.com/en-us/windows/win32/wcs/advanced-color-icc-profiles). In that case the system handles display mapping. When a supported non-sRGB SDR profile is returned, the renderer converts visible tiles and thumbnails during upload and invalidates them on a profile change. Custom profiles add work during painting. The CPU photo, clipboard and print data stay independent of monitor-specific corrections.

This path clips colors outside the SDR working space. General wide-gamut ICC output, soft proofing and printer profile selection remain outside this preview.

## HDR video playback

[Video settings](interface.md#video-playback) apply to videos that mpv identifies as PQ or HLG. Ordinary opening pictures use a separate decoder that scales frames to 8-bit BGRA. Off can use these pictures for compatible HDR base layers because playback also bypasses HDR tone mapping. Dolby Vision Profile 5 waits for playback in Off mode. Switching into or out of Off discards cached opening pictures and cancels pending preview work. The small strip and seek thumbnails remain approximate.

**Automatic** uses mpv’s display-aware defaults. On confirmed SDR outputs, Automatic and the SDR fallback for HDR passthrough can use a separate tone-mapped opening picture. A silent mpv instance renders through D3D11 software rendering with an 80-nit, gamma 2.2 SDR target. Its window capture is limited to 640 pixels on the long edge. Scaling and scene analysis can cause small differences from playback. Unmapped HDR previews are never substituted. Active HDR displays and unknown outputs wait for playback.

This extra work is limited to local clips with at most 1920 × 1080 source pixels, at least eight available logical processors and a cache budget of at least 128 MiB. The cache still holds at most three pictures. The temporary renderer closes after extraction. See [HDR video checks](verification.md#hdr-video-checks) for timings and memory costs.

**Off** normally removes Dolby Vision and HDR10+ metadata from the display pipeline. Removing Dolby Vision can restore the base layer’s HLG tags, so a second filter then sets BT.709 primaries and BT.1886 transfer for display. This lets you inspect the decoded levels and can look flat. A Dolby Vision track can report PQ during playback even when its base layer uses HLG.

**Dolby Vision Profile 5** needs Dolby Vision processing to reconstruct colors. Off retains that conversion and applies the SDR display tags without HDR tone mapping. The scaled opening decoder cannot reproduce those colors, so the player skips its preview.

When a nearby video has an HDR opening picture cached in Off mode, the playback worker checks the file revision before applying both filters at load time. On a miss it checks the decoded source and waits for the corrected frame before revealing playback. The filters are local to the file.

**HDR passthrough** requests [source color metadata](https://mpv.io/manual/master/#options-target-colorspace-hint-mode) when the active Windows output reports HDR. The driver, Windows compositor and display still determine the final appearance.

These choices leave SDR video playback, original files, photo processing and Quick Edit export settings unchanged.

## High precision inspection

On an active HDR output, choose **Inspect → High precision on HDR display** from the right-click menu. The command opens an experimental fullscreen view. Escape exits fullscreen. Switching photos, starting comparison or changing display mode restores SDR. The viewer does not change Windows HDR settings. If the command reports an unavailable output, the ordinary color-managed frame stays usable.

The [precision decoder](../crates/ultrapxl-image/src/precision.rs) produces linear premultiplied RGBA16F. The [flip backend](../crates/ultrapxl-desktop/src/render/flip.rs) uses a floating-point scRGB swap chain. In this space 1.0 corresponds to 80 cd/m², and negative channels and values above one can represent colors outside the standard SDR range. See [Microsoft’s Advanced Color guidance](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range). The final result depends on Windows, the monitor and its calibration.

- Supported 10-bit PQ and HLG AVIF stills use the same eligibility rules as accelerated SDR conversion. The precision path preserves the original transfer function’s luminance without applying the SDR highlight curve. BT.2020 primaries convert to linear scRGB. HLG uses the existing 1,000 cd/m² reference model.
- Non-interlaced 16-bit PNGs in normal orientation use the sRGB transfer curve. Untagged or sRGB grayscale and color samples with optional explicit alpha are supported. Other profiles, color keys, custom transfer metadata and rotations can require SDR.
- Radiance and OpenEXR use the scene-linear interpretation above with 1.0 at 80 cd/m². No automatic exposure or gamut inference is applied.
- The additional CPU buffer has a 256 MiB ceiling (33,554,432 pixels) and a 16,384-pixel side limit. Memory headroom, intermediate buffers, graphics resources and device capabilities may impose lower limits. The default SDR frame stays available. Copy, print, histogram and pixel sampling use SDR data. Activating the histogram or pixel probe returns to SDR.
- SDR monitor conversion is bypassed for this explicit scRGB view. Physical HDR highlights, wide-gamut panel behavior and cross-monitor transitions still need checks on active HDR hardware.

## Checks for changes

- Compare tagged sRGB, Display P3 and Adobe RGB patches representing the same in-gamut colors against an independent reference transform with the same rendering intent. Set channel tolerances before testing. Include ICC v2 and v4 cases from the [International Color Consortium test](https://www.color.org/version4html/).
- Check transparent edges, grayscale, invalid or missing profiles, EXIF rotations, thumbnails and animation frames. Verify unchanged dimensions, alpha and file bytes. Confirm that identity conversions preserve decoded pixels.
- Check both renderers at Fit and 100% while moving between differently profiled displays. Test automatic color management on and off. GPU readback alone cannot establish final display accuracy.
- Compare release builds on identical tagged and untagged folders. Record first draw, navigation p95, inspection latency, CPU and graphics memory, and any extra allocations. Keep [ordered navigation and full-resolution inspection](product.md#image-fidelity-and-efficiency) intact.
