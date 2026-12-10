#!/usr/bin/env bash
# Renders the recovery sheet twice per language, once with the Typst CLI and
# once with this spike, rasterises both and counts the pixels that differ.
#
# Needs: typst (CLI), pdftoppm (poppler-utils), compare (ImageMagick).
# Output: target/compare/
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
tpl="$here/../../templates/recovery-sheet"
out="$here/target/compare"
mkdir -p "$out"

cargo build --release --quiet --manifest-path "$here/Cargo.toml"

# The CLI gets the same six font files the spike bundles, and nothing else.
# With system fonts it picks whatever the machine has (on Fedora 45: the
# variable NotoSans[wght].ttf), so the reference would depend on the machine.
fonts="$out/fonts"
mkdir -p "$fonts"
ln -sf /usr/share/fonts/google-noto/NotoSans-{Regular,Bold}.ttf \
       /usr/share/fonts/dejavu-sans-fonts/DejaVuSans{,-Bold}.ttf \
       /usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono{,-Bold}.ttf "$fonts/"

status=0
for lang in es en; do
  # Reference: the Typst CLI, limited to the bundled fonts.
  typst compile "$tpl/recovery-sheet.typ" --input data=example.json --input lang="$lang" \
    --ignore-system-fonts --ignore-embedded-fonts --font-path "$fonts" "$out/cli-$lang.pdf" \
    2>"$out/cli-$lang.log" || { cat "$out/cli-$lang.log"; exit 1; }
  # Spike: the typst crate with bundled fonts only.
  "$here/target/release/sheet-render" --lang "$lang" --out "$out/rust-$lang.pdf" 2>/dev/null

  rm -f "$out"/cli-"$lang"-*.png "$out"/rust-"$lang"-*.png
  pdftoppm -r 100 -png "$out/cli-$lang.pdf" "$out/cli-$lang"
  pdftoppm -r 100 -png "$out/rust-$lang.pdf" "$out/rust-$lang"

  for cli_png in "$out"/cli-"$lang"-*.png; do
    page="${cli_png##*-}"
    rust_png="$out/rust-$lang-$page"
    if [[ ! -f "$rust_png" ]]; then
      echo "$lang page ${page%.png}: missing in the Rust render"; status=1; continue
    fi
    # `compare` prints the differing-pixel count on stderr and exits 1 when they differ.
    diff=$(compare -metric AE "$cli_png" "$rust_png" "$out/diff-$lang-$page" 2>&1 >/dev/null || true)
    echo "$lang page ${page%.png}: ${diff%% *} differing pixels"
    [[ "${diff%% *}" == "0" ]] || status=1
  done
  n_cli=$(ls "$out"/cli-"$lang"-*.png | wc -l)
  n_rust=$(ls "$out"/rust-"$lang"-*.png | wc -l)
  [[ "$n_cli" == "$n_rust" ]] || { echo "$lang: page count differs (CLI $n_cli, Rust $n_rust)"; status=1; }
done

echo "PDFs and diff images in $out"
exit $status
