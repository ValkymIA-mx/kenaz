//! M0 spike for D5: render the recovery sheet from Rust with the `typst` crate.
//!
//! Throwaway code. It answers:
//! - Can the app render `templates/recovery-sheet/recovery-sheet.typ` itself,
//!   offline, with no Typst CLI and no system fonts?
//! - Can it make the `qr_svg` values from an `otpauth://` URI in Rust?
//! - What does embedding cost (binary size, render time)?
//!
//! Usage:
//!   sheet-render [--lang es|en] [--data FILE] [--qr] [--out FILE]
//!
//!   --data  sheet data (default: templates/recovery-sheet/example.json)
//!   --qr    replace every `oath[].qr_svg` with one generated here from the
//!           account's otpauth:// URI (instead of the qrencode output in the file)
//!   --out   PDF to write (default: target/sheet-<lang>.pdf)

use std::path::PathBuf;
use std::time::Instant;

use typst::diag::{FileError, FileResult, SourceDiagnostic, Warned};
use typst::foundations::{Bytes, Datetime, Dict, Duration, Str, Value};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

/// The template is compiled into the binary: nothing to install next to it.
const TEMPLATE: &str = include_str!("../../../templates/recovery-sheet/recovery-sheet.typ");

/// Fonts the template asks for, bundled so the sheet looks the same on every
/// machine and never depends on what the user has installed.
/// Paths are Fedora's (spike only); the real crate would vendor the files.
const FONTS: &[(&str, &[u8])] = &[
    (
        "Noto Sans",
        include_bytes!("/usr/share/fonts/google-noto/NotoSans-Regular.ttf"),
    ),
    (
        "Noto Sans Bold",
        include_bytes!("/usr/share/fonts/google-noto/NotoSans-Bold.ttf"),
    ),
    (
        "DejaVu Sans",
        include_bytes!("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf"),
    ),
    (
        "DejaVu Sans Bold",
        include_bytes!("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf"),
    ),
    (
        "DejaVu Sans Mono",
        include_bytes!("/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf"),
    ),
    (
        "DejaVu Sans Mono Bold",
        include_bytes!("/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Bold.ttf"),
    ),
];

/// A Typst "world" with exactly two files: the template and the sheet data.
/// Any other file access fails, which proves the render is self-contained.
struct SheetWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    main: Source,
    data_id: FileId,
    data: Bytes,
}

fn project_file(path: &str) -> FileId {
    RootedPath::new(
        VirtualRoot::Project,
        VirtualPath::new(path).expect("valid path"),
    )
    .intern()
}

impl SheetWorld {
    fn new(lang: &str, data_json: String) -> Self {
        let fonts: Vec<Font> = FONTS
            .iter()
            .flat_map(|(_, bytes)| Font::iter(Bytes::new(*bytes)))
            .collect();
        let book = FontBook::from_fonts(&fonts);

        // The template reads `sys.inputs.data` (a path) and `sys.inputs.lang`.
        let inputs: Dict = [
            (Str::from("data"), Value::Str(Str::from("data.json"))),
            (Str::from("lang"), Value::Str(Str::from(lang))),
        ]
        .into_iter()
        .collect();
        let library = Library::builder().with_inputs(inputs).build();

        let main = Source::new(project_file("/recovery-sheet.typ"), TEMPLATE.to_owned());

        Self {
            library: LazyHash::new(library),
            book: LazyHash::new(book),
            fonts,
            main,
            data_id: project_file("/data.json"),
            data: Bytes::from_string(data_json),
        }
    }
}

impl World for SheetWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(not_found(id))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.data_id {
            Ok(self.data.clone())
        } else {
            Err(not_found(id))
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    // The template prints `sheet.printed` from the data, never today's date.
    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn not_found(id: FileId) -> FileError {
    FileError::NotFound(PathBuf::from(id.vpath().get_with_slash()))
}

// ---------- QR codes ----------

/// Percent-encodes everything outside RFC 3986's unreserved set.
fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The `otpauth://` setup link for one 6-digit code account, in the
/// Key Uri Format that authenticator apps (and the YubiKey tools) read.
fn otpauth_uri(a: &serde_json::Value) -> Option<String> {
    let issuer = a["issuer"].as_str()?;
    let account = a["account"].as_str()?;
    let secret = a["secret"].as_str()?;
    let algorithm = a["algorithm"].as_str().unwrap_or("SHA1");
    let digits = a["digits"].as_u64().unwrap_or(6);
    let period = a["period"].as_u64().unwrap_or(30);
    Some(format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm={}&digits={}&period={}",
        pct(issuer),
        pct(account),
        secret,
        pct(issuer),
        algorithm,
        digits,
        period,
    ))
}

fn qr_svg(text: &str) -> String {
    use qrcode::render::svg;
    use qrcode::{EcLevel, QrCode};
    QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M)
        .expect("otpauth URI fits in a QR code")
        .render::<svg::Color>()
        .quiet_zone(true)
        .min_dimensions(200, 200)
        .build()
}

/// Replaces every `oath[].qr_svg` with one generated here. Returns how many.
fn regenerate_qr(data: &mut serde_json::Value) -> usize {
    let Some(accounts) = data.get_mut("oath").and_then(|v| v.as_array_mut()) else {
        return 0;
    };
    let mut n = 0;
    for a in accounts {
        if let Some(uri) = otpauth_uri(a) {
            a["qr_svg"] = serde_json::Value::String(qr_svg(&uri));
            println!("  qr: {uri}");
            n += 1;
        }
    }
    n
}

// ---------- CLI ----------

fn print_diag(kind: &str, d: &SourceDiagnostic) {
    eprintln!("{kind}: {}", d.message);
    for hint in &d.hints {
        eprintln!("  hint: {}", hint.v);
    }
}

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut lang = String::from("es");
    let mut data_path = manifest.join("../../templates/recovery-sheet/example.json");
    let mut out: Option<PathBuf> = None;
    let mut qr = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lang" => lang = args.next().expect("--lang needs es or en"),
            "--data" => data_path = args.next().expect("--data needs a file").into(),
            "--out" => out = Some(args.next().expect("--out needs a file").into()),
            "--qr" => qr = true,
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    let out = out.unwrap_or_else(|| manifest.join(format!("target/sheet-{lang}.pdf")));

    let raw = std::fs::read_to_string(&data_path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", data_path.display()));
    let mut data: serde_json::Value = serde_json::from_str(&raw).expect("sheet data is JSON");
    if qr {
        let n = regenerate_qr(&mut data);
        println!("regenerated {n} QR code(s) in Rust");
    }

    let t0 = Instant::now();
    let world = SheetWorld::new(&lang, data.to_string());
    let t_world = t0.elapsed();

    let t1 = Instant::now();
    let Warned { output, warnings } = typst::compile::<PagedDocument>(&world);
    let t_compile = t1.elapsed();
    for w in &warnings {
        print_diag("warning", w);
    }
    let doc = match output {
        Ok(doc) => doc,
        Err(errors) => {
            for e in &errors {
                print_diag("error", e);
            }
            std::process::exit(1);
        }
    };

    let t2 = Instant::now();
    let pdf = match typst_pdf::pdf(&doc, &typst_pdf::PdfOptions::default()) {
        Ok(pdf) => pdf,
        Err(errors) => {
            for e in &errors {
                print_diag("error", e);
            }
            std::process::exit(1);
        }
    };
    let t_pdf = t2.elapsed();

    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).expect("create output folder");
    }
    std::fs::write(&out, &pdf).expect("write PDF");

    let font_bytes: usize = FONTS.iter().map(|(_, b)| b.len()).sum();
    println!(
        "{}: {} page(s), {} KiB; fonts bundled {} KiB ({} faces); world {:?}, compile {:?}, pdf {:?}",
        out.display(),
        doc.pages().len(),
        pdf.len() / 1024,
        font_bytes / 1024,
        world.fonts.len(),
        t_world,
        t_compile,
        t_pdf,
    );
}
