# Privacy in UltraPXL

UltraPXL works with local files without an account, cloud library, advertising, usage analytics or an automatic crash uploader. The app does not send your media, file names, playlists, editing projects or preferences to the developer.

## What stays on your computer

- To reuse a window, UltraPXL passes selected paths locally to the matching viewer. Window behavior preferences are stored in opening.json alongside the other settings.
- Opening media reads its folder. UltraPXL may preload nearby local files and create previews. A file you open from a network share or cloud folder can trigger a download by Windows or your storage provider.
- The installed app saves settings in `%LOCALAPPDATA%\UltraPXL`. Portable builds with the `UltraPXL.portable` marker use `Data` next to the program. Optional resume history stores file identifiers and positions. Turning off the relevant history setting clears its entries.
- The optional RAW disk cache can keep up to 2 GiB of unencrypted, full-resolution display pixels in the settings folder, including photos whose originals you have deleted. Turning off caching leaves those files in place. Close UltraPXL and remove the RawCache subfolder to clear it before sharing a portable copy.
- Quick Edit projects, presets, saved playlists and exports can contain paths, tags or other private information. A project can reveal the location of a redaction. Share an exported copy after checking its metadata.
- The app can show track details in Windows media controls. Copying, printing, opening another app and setting wallpaper share the requested content with Windows or your chosen program.
- Uninstalling preserves personal data. Close the app before moving or deleting its settings folder. Back up projects first.

## When UltraPXL connects

The **Just me** installation checks GitHub Releases in the background at most once per day during normal use and downloads newer verified installers. Turn off **Automatic updates on exit** under **More → About UltraPXL** for manual checks only. All users, portable and development builds only check when you ask. Opening a web link launches your browser.

GitHub and its download hosts receive normal HTTPS request information, including your IP address and the requested release or asset. Checks use the product name as the user agent without a unique device identifier. GitHub's [privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) covers its services.

Developer build scripts can fetch dependencies and runtime files. They are separate from normal use. Windows, hardware drivers, third-party software and storage providers have their own privacy settings. UltraPXL does not change Windows diagnostics settings.

[Project home](README.md) · [Report a security concern](SECURITY.md)
