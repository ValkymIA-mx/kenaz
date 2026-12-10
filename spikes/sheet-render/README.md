# Spike: render the recovery sheet from Rust (D5)

M0 throwaway code ([phase 0](../../docs/roadmap/phase-0-spikes.md), SHEET lane). It answers D5: embed the `typst` crate in the app, or ship the Typst CLI. The real `crates/sheet` is written in M1.

## Run

```sh
cargo run --release -- --lang es            # → target/sheet-es.pdf
cargo run --release -- --lang en --qr       # QR codes generated in Rust from otpauth:// URIs
./compare.sh                                # Rust render vs Typst CLI, pixel by pixel
```

`compare.sh` needs `typst`, `pdftoppm` (poppler-utils) and `compare` (ImageMagick).

## What it does

- Implements Typst's `World` with exactly two files: the template (compiled into the binary) and the sheet data (in memory). Any other file access fails, so the render is offline and self-contained.
- Bundles the six font files the template asks for (Noto Sans and DejaVu Sans regular and bold, DejaVu Sans Mono regular and bold) and uses no system fonts.
- Passes `data` and `lang` through `sys.inputs`, as the template expects.
- `--qr` replaces each `oath[].qr_svg` with an SVG made by the `qrcode` crate from the account's `otpauth://totp/…` URI.

## Results (Fedora 45 host, 2026-12-02, typst 0.15.1)

| Check | Result |
|---|---|
| Renders `example.json`, es and en | Yes, 3 pages each |
| Same output as the Typst CLI | **0 differing pixels** on all 6 pages at 100 dpi, when the CLI gets the same six fonts |
| Render time (release, warm) | ~3 ms setup, ~30 ms compile, ~8 ms PDF. The first run in a process takes ~85 ms compile |
| PDF size | ~90 KiB (~105 KiB with the Rust QR codes) |
| Binary size, stripped | **41 MiB**, of which 3.3 MiB are the bundled fonts. For comparison, the Typst CLI alone is 52 MiB stripped |
| QR codes from Rust | Generated and placed on the sheet. **Not yet checked with a scanner** (see open items) |

**Fonts matter more than expected.** With system fonts, the CLI on Fedora 45 picked the variable `NotoSans[wght].ttf` instead of the static files, and the output differed along the edges of all Noto Sans text. A sheet rendered with system fonts depends on the user's machine; bundled fonts make it the same everywhere.

## Recommendation for D5

**Embed the `typst` crate.** It renders exactly what the CLI renders, needs no second program installed or shipped, keeps the sheet data in memory (it never touches disk, which matters because the sheet holds secrets), and is smaller than shipping the CLI. Bundle the fonts with the app.

Costs to accept:
- About 38 MiB of the binary is Typst itself. Worth checking in M1 whether any Typst features can be turned off.
- Typst's library API changes between minor versions (0.15 moved `FileId` to `RootedPath` and `PagedDocument` to `typst-layout`). Pin the exact version, like `yubikit`.

## Open items

- **Scan the Rust QR codes.** Open `target/sheet-es-rustqr.pdf` and scan each code with a phone authenticator app, or install `zbar` (`sudo dnf install zbar`) and run `zbarimg` on a `pdftoppm` render. Each should read as `otpauth://totp/GitHub:ana%40example.com?secret=…`.
- **Template warnings:** the monospace fallback list in `recovery-sheet.typ` names `Noto Sans Mono` and `Liberation Mono`, which aren't bundled, so Typst warns on every render. Harmless (DejaVu Sans Mono comes first and is used), but the list could be cut to the bundled font.
- **Font licences:** Noto (OFL-1.1) and DejaVu (Bitstream Vera licence) both allow bundling; the real crate vendors the files with their licence texts instead of reading Fedora's paths.
- **Printing:** M1 hands the PDF bytes to the OS viewer for printing; not covered here.
