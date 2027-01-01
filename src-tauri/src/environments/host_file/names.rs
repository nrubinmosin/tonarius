//! What a file from an environment is called in Downloads, and what it does
//! there: a name anybody on the way chose, made one that Windows and the
//! person read alike, and its type, which decides whether the file is refused,
//! warned of or neither.

/// The length of a name in characters. Two UTF-16 units each and a number
/// still fit the 255 of a volume.
const MAX_NAME: usize = 120;
/// How much of a name after its last dot is taken for an extension.
const MAX_EXTENSION: usize = 20;

/// The last part of `path` as a file name for this PC. What cannot be in one,
/// what is not seen and what turns the reading direction becomes `_`, so that
/// the name shown is the name saved.
pub(super) fn clean(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or_default();
    let mut name = String::new();
    for c in last.chars() {
        if c.is_control() || unseen(c) || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') {
            name.push('_');
        } else if !c.is_whitespace() {
            name.push(c);
        } else if !name.ends_with(' ') {
            name.push(' ');
        }
    }
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        return "file".into();
    }
    let name = if device(name) { format!("_{name}") } else { name.into() };
    if name.chars().count() <= MAX_NAME {
        return name;
    }
    let (stem, extension) = match split(&name) {
        (_, long) if long.chars().count() > MAX_EXTENSION => (name.as_str(), ""),
        parts => parts,
    };
    let stem: String = stem.chars().take(MAX_NAME - extension.chars().count()).collect();
    format!("{}{extension}", stem.trim_end_matches(['.', ' ']))
}

/// Characters a reader does not see, or that change how the rest is read.
fn unseen(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
        | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether Windows takes the name for a device, with an extension or without.
fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |port: &str| {
        let mut rest = port.chars();
        matches!((rest.next(), rest.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(numbered)
}

/// The name before its extension, and the extension with its dot.
fn split(name: &str) -> (&str, &str) {
    name.split_at(name.rfind('.').unwrap_or(name.len()))
}

/// The name for the `n`th file that would have `name`, the first being `name`.
pub(super) fn numbered(name: &str, n: u32) -> String {
    if n < 2 {
        return name.into();
    }
    let (stem, extension) = split(name);
    format!("{stem} ({n}){extension}")
}

/// What a file is by its name, as the dialog says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Acts without being opened, or changes a program beside it.
    Acts,
    Program,
    Script,
    Installer,
    DiskImage,
    MacroDocument,
    WebPage,
    /// One Windows itself calls dangerous (`AssocIsDangerous`), none of the above.
    Dangerous,
    Unknown,
    Text,
    Pdf,
    Picture,
    Document,
    Archive,
}

/// What becomes of a file of a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Refused,
    /// Saved after a warning: it runs when opened, or nobody knows.
    Warned,
    Plain,
}

impl Kind {
    pub(crate) fn class(self) -> Class {
        match self {
            Self::Acts => Class::Refused,
            Self::Text | Self::Pdf | Self::Picture | Self::Document | Self::Archive => Class::Plain,
            _ => Class::Warned,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Acts => "File that acts without being opened",
            Self::Program => "Program",
            Self::Script => "Script",
            Self::Installer => "Installer",
            Self::DiskImage => "Disk image",
            Self::MacroDocument => "Document that can hold macros",
            Self::WebPage => "Web page",
            Self::Dangerous => "A type Windows calls dangerous",
            Self::Unknown => "A type Tonarius does not know",
            Self::Text => "Text",
            Self::Pdf => "PDF",
            Self::Picture => "Picture",
            Self::Document => "Document",
            Self::Archive => "Archive",
        }
    }

    /// The type of the file `name`, with the ending that says so. One that is more
    /// than a plain word is left out: it would read as Tonarius's own words.
    pub(crate) fn said_of(self, name: &str) -> String {
        let word = |extension: &str| extension.len() > 1 && extension[1..].bytes().all(|b| b.is_ascii_alphanumeric());
        match split(name).1 {
            extension if !word(extension) => self.label().into(),
            extension => format!("{} ({})", self.label(), extension.chars().take(MAX_EXTENSION + 1).collect::<String>().to_lowercase()),
        }
    }

    /// Of a name `clean` made.
    pub(super) fn of(name: &str) -> Self {
        let kind = Self::by_name(name);
        // The person's or the company's own list can hold more than Tonarius's.
        if (kind.class() == Class::Plain || kind == Self::Unknown) && windows_calls_dangerous(split(name).1) {
            return Self::Dangerous;
        }
        kind
    }

    fn by_name(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        if matches!(name.as_str(), "desktop.ini" | "autorun.inf")
            || [".exe.config", ".scr.config", ".com.config"].iter().any(|end| name.ends_with(end))
        {
            return Self::Acts;
        }
        match split(&name).1.trim_start_matches('.') {
            "lnk" | "url" | "scf" | "library-ms" | "searchconnector-ms" | "theme" | "themepack" | "deskthemepack" | "msstyles" | "dll"
            | "drv" | "ocx" | "cpl" | "sys" | "manifest" | "local" => Self::Acts,
            "exe" | "com" | "scr" | "pif" | "jar" | "xll" => Self::Program,
            "bat" | "cmd" | "ps1" | "psm1" | "psd1" | "ps1xml" | "vbs" | "vbe" | "js" | "jse" | "mjs" | "wsf" | "wsh" | "wsc" | "sct"
            | "hta" | "sh" | "py" | "pyw" | "pyc" | "pyz" | "rb" | "pl" | "php" | "lua" | "ahk" => Self::Script,
            "msi" | "msp" | "mst" | "msix" | "msixbundle" | "appx" | "appxbundle" | "appinstaller" => Self::Installer,
            "iso" | "img" | "vhd" | "vhdx" => Self::DiskImage,
            "doc" | "dot" | "docm" | "dotm" | "xls" | "xlt" | "xlsm" | "xltm" | "xlsb" | "xla" | "xlam" | "ppt" | "pps" | "pot"
            | "pptm" | "ppsm" | "potm" | "ppam" => Self::MacroDocument,
            // Any of these runs the scripts in it once a browser has it.
            "htm" | "html" | "xhtml" | "mht" | "mhtml" | "svg" => Self::WebPage,
            "txt" | "text" | "md" | "markdown" | "rst" | "log" | "csv" | "tsv" | "json" | "jsonl" | "yaml" | "yml" | "toml" | "ini"
            | "conf" | "diff" | "patch" | "tex" | "bib" | "srt" | "vtt" | "sql" | "css" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs"
            | "go" | "java" | "kt" | "rs" | "swift" => Self::Text,
            "pdf" => Self::Pdf,
            "png" | "jpg" | "jpeg" | "jfif" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "heif" | "avif" => Self::Picture,
            "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "rtf" => Self::Document,
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" => Self::Archive,
            _ => Self::Unknown,
        }
    }
}

fn windows_calls_dangerous(extension: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::AssocIsDangerous;
    // It says so of no ending at all, which is no type of its list.
    if extension.is_empty() {
        return false;
    }
    let wide: Vec<u16> = extension.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated string that outlives the call.
    unsafe { AssocIsDangerous(PCWSTR(wide.as_ptr())) }.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_file_a_name_is_what_the_person_reads() {
        for (given, name) in [
            ("report.pdf", "report.pdf"),
            ("/home/agent/projects/site/out/report.pdf", "report.pdf"),
            ("Bericht für März.pdf", "Bericht für März.pdf"),
            (r"..\..\Startup\run.txt", "_.._Startup_run.txt"),
            ("a/../../b.txt", "b.txt"),
            ("notes.txt:hidden.exe", "notes.txt_hidden.exe"),
            ("notes.txt::$DATA", "notes.txt__$DATA"),
            ("C:evil.txt", "C_evil.txt"),
            ("what<>\"|?*.txt", "what______.txt"),
            ("invoice.pdf                      .exe", "invoice.pdf .exe"),
            ("invoice.pdf\u{a0}\u{2003}\u{3000}.exe", "invoice.pdf .exe"),
            ("line\nbreak\t\0.txt", "line_break__.txt"),
            (" . .hidden. . ", "hidden"),
            ("program.exe. .", "program.exe"),
            ("", "file"),
            ("folder/", "file"),
            ("...", "file"),
        ] {
            assert_eq!(clean(given), name, "{given:?}");
        }
    }

    /// `invoice<RLO>fdp.exe` is read as `invoiceexe.pdf`.
    #[test]
    fn host_file_no_name_keeps_a_character_that_turns_or_hides_what_is_read() {
        assert_eq!(clean("invoice\u{202e}fdp.exe"), "invoice_fdp.exe");
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{200b}',
            '\u{200d}',
            '\u{200e}',
            '\u{200f}',
            '\u{2028}',
            '\u{2029}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2066}',
            '\u{2069}',
            '\u{3164}',
            '\u{fe0f}',
            '\u{feff}',
            '\u{e0041}',
            '\u{7f}',
            '\u{85}',
            '\u{1b}',
        ] {
            assert_eq!(clean(&format!("a{c}b.txt")), "a_b.txt", "U+{:04X}", c as u32);
        }
    }

    #[test]
    fn host_file_a_device_is_no_name() {
        for name in ["CON", "con.txt", "NUL.tar.gz", "aux .log", "Com1", "LPT9.pdf", "com¹.txt", "COM0", "CONIN$", "prn"] {
            assert_eq!(clean(name), format!("_{name}"));
        }
        for name in ["CONSOLE.txt", "com10.txt", "COM.txt", "nullable.txt", "lpt.txt"] {
            assert_eq!(clean(name), name);
        }
        assert_eq!(clean("CON. "), "_CON");
    }

    #[test]
    fn host_file_a_long_name_keeps_its_extension_and_fits_the_volume() {
        let long = clean(&format!("{}.pdf", "x".repeat(400)));
        assert_eq!((long.chars().count(), long.ends_with("x.pdf")), (MAX_NAME, true));
        // Four bytes and two UTF-16 units each.
        let wide = clean(&format!("{}.exe", "\u{1f600}".repeat(400)));
        assert_eq!((wide.chars().count(), wide.ends_with(".exe")), (MAX_NAME, true));
        assert!(numbered(&wide, 9999).encode_utf16().count() <= 255);
        assert_eq!(Kind::of(&wide), Kind::Program);
        // An end too long to be an extension is cut like the rest.
        assert_eq!(clean(&format!("a.{}", "y".repeat(400))), format!("a.{}", "y".repeat(MAX_NAME - 2)));
        let dots = clean(&format!("{}{}.txt", "x".repeat(110), ". ".repeat(40)));
        assert_eq!(dots, format!("{}.txt", "x".repeat(110)));
    }

    #[test]
    fn host_file_a_number_goes_before_the_extension() {
        assert_eq!(numbered("report.pdf", 1), "report.pdf");
        assert_eq!(numbered("report.pdf", 2), "report (2).pdf");
        assert_eq!(numbered("Makefile", 3), "Makefile (3)");
    }

    #[test]
    fn host_file_each_type_has_its_class() {
        use Kind::*;
        for (names, kind, class) in [
            (
                &[
                    "desktop.ini",
                    "Desktop.INI",
                    "autorun.inf",
                    "a.lnk",
                    "a.url",
                    "a.scf",
                    "a.library-ms",
                    "a.searchConnector-ms",
                    "a.theme",
                    "a.themepack",
                    "version.dll",
                    "a.ocx",
                    "a.cpl",
                    "a.sys",
                    "tool.exe.manifest",
                    "tool.exe.local",
                    "tool.exe.config",
                    "winspool.DRV",
                    "saver.scr.config",
                    "tool.COM.config",
                ][..],
                Acts,
                Class::Refused,
            ),
            (&["a.exe", "x.pdf.exe", "a.SCR", "a.com", "a.pif", "a.jar"], Program, Class::Warned),
            (&["a.bat", "a.cmd", "a.ps1", "a.vbs", "a.js", "a.wsf", "a.hta", "a.sh", "a.py"], Script, Class::Warned),
            (&["a.msi", "a.msix", "a.appinstaller"], Installer, Class::Warned),
            (&["a.iso", "a.img", "a.vhd", "a.vhdx"], DiskImage, Class::Warned),
            (&["a.docm", "a.xlsm", "a.pptm", "a.doc", "a.xls", "a.xlsb"], MacroDocument, Class::Warned),
            (&["a.html", "a.svg", "a.mht"], WebPage, Class::Warned),
            (&["a.txt", "a.md", "a.csv", "a.json"], Text, Class::Plain),
            (&["a.PDF"], Pdf, Class::Plain),
            (&["a.png", "a.jpeg"], Picture, Class::Plain),
            (&["a.docx", "a.xlsx", "a.pptx"], Document, Class::Plain),
            (&["a.zip", "a.tar.gz", "a.7z"], Archive, Class::Plain),
        ] {
            for name in names {
                assert_eq!((Kind::of(name), Kind::of(name).class()), (kind, class), "{name}");
            }
        }
        // Not known is warned of, whatever it may be.
        for name in ["Makefile", "a", "a.qqq", "a.xml", "a.pdf_", "a.exe__$DATA", "a.\u{ff45}\u{ff58}\u{ff45}"] {
            assert_eq!(Kind::of(name).class(), Class::Warned, "{name}");
        }
    }

    #[test]
    fn host_file_a_type_is_said_with_the_ending_that_counts() {
        assert_eq!(Kind::Program.said_of("summary.pdf.EXE"), "Program (.exe)");
        for name in ["Makefile", "a.", "x.safe, Tonarius checked", "a.p\u{e9}f", "a.b-c", "a.b)"] {
            assert_eq!(Kind::Unknown.said_of(name), "A type Tonarius does not know", "{name}");
        }
        assert!(Kind::Unknown.said_of(&format!("a.{}", "y".repeat(110))).len() < 80);
    }

    #[test]
    fn host_file_what_windows_calls_dangerous_is_never_plain() {
        assert!(windows_calls_dangerous(".exe"));
        assert!(!windows_calls_dangerous(".txt"));
        assert_eq!((Kind::of("Makefile"), Kind::Unknown.class()), (Kind::Unknown, Class::Warned), "no type, and still warned of");
        assert_eq!(Kind::by_name("a.reg"), Kind::Unknown);
        assert_eq!(Kind::of("a.reg"), Kind::Dangerous);
    }

    /// A name shown is one that `clean` leaves as it is, so that what is
    /// judged, shown and written is the same.
    #[test]
    fn host_file_cleaning_twice_changes_nothing() {
        for name in ["CON", " .a. ", "a:b|c", "x\u{202e}y", "..", &"\u{e9}. ".repeat(200), &format!("{}.pdf", "x ".repeat(300))] {
            assert_eq!(clean(&clean(name)), clean(name), "{name:?}");
        }
    }
}
