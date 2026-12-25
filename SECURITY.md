# Security

Please [report a vulnerability privately](https://github.com/Avaxerrr/UltraPXL/security/advisories/new). Include the version, Windows build, affected file type, expected behavior and the smallest safe reproduction. Remove private paths, personal media, location metadata and credentials. Use [Issues](https://github.com/Avaxerrr/UltraPXL/issues) for ordinary bugs.

During preview development, fixes target the latest source and preview build. There is no long-term support branch.

## Trust and updates

Download from the [project releases](https://github.com/Avaxerrr/UltraPXL/releases). The preview does not use a Windows Authenticode certificate. The per-user updater verifies a separate ECDSA P-256 signature over the platform, version, installer size and SHA-256 digest with the public key embedded in the viewer. The updater rejects older or equal versions and rechecks the installer before starting it. There is no unsigned fallback.

The first installation requires a trusted download. A checksum alongside a download can detect corruption. To authenticate an installer independently, use the verifier and release public key from an already trusted checkout. See [release verification](CONTRIBUTING.md#publish-a-windows-release). Portable and all-users updates are manual. An administrator runs setup for the shared copy. The viewer never requests elevation for a background update.

Treat files from unknown sources with care. A media file can exercise Windows and third-party decoders. Keep Windows and your media engines up to date. Avoid replacing files inside the app directory with binaries from untrusted sources.
