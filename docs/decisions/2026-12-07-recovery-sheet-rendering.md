# Recovery sheet rendering (D5)

**Date:** 2026-12-07
**Status:** accepted

## Decision

- **The app embeds the `typst` crate** to render the recovery sheet. It does not ship or call the Typst CLI.
- **The template and its fonts are bundled** with the app (Noto Sans and DejaVu Sans regular and bold, DejaVu Sans Mono regular and bold). Rendering never uses system fonts.
- The sheet data stays in memory: Typst reads it through its `World` interface, never from a file on disk.
- `typst`, `typst-layout` and `typst-pdf` are pinned to an exact version (0.15.1 for now).

## Why

Checked in the M0 spike (`spikes/sheet-render/`, 2026-12-02):

| | Embedded crate | Typst CLI |
|---|---|---|
| Output | Identical: 0 differing pixels on all 6 pages (es, en) with the same fonts | Reference |
| Extra program to install or ship | None | Yes |
| Sheet data | In memory only | Has to be written to a file for the CLI to read: secrets on disk |
| Size (stripped) | 41 MiB for the whole spike, fonts included | 52 MiB for the CLI alone |
| Render time | ~40 ms | Process start on top |

With system fonts, the CLI on Fedora 45 picked the variable Noto Sans and the output changed, so bundled fonts are needed in either case.

## Consequences

- `crates/sheet` (M1) implements a `World` with only the template and the data, and vendors the font files with their licence texts (OFL-1.1, Bitstream Vera).
- About 38 MiB of the app binary is Typst. M1 checks whether any Typst features can be turned off.
- Typst's library API changes between minor versions (0.15 moved `FileId` and `PagedDocument`); upgrades are deliberate, with the sheet comparison re-run.
- QR codes for 6-digit code accounts are generated in Rust (`qrcode` crate) from the `otpauth://` URI.