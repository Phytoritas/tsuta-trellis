//! What an entry is, read from its extension.

macro_rules! kinds {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Kind { $($name),+ }

        impl Kind {
            pub const ALL: &'static [Kind] = &[$(Kind::$name),+];
        }
    };
}

kinds! {
    Other, Folder, App, Picture, Movie, Music, Pdf, Excel, Table, Word, Slides, Hangul, Text, Code,
    Archive, Program, Shortcut, Font,
}

impl Kind {
    pub(crate) fn from_number(number: u8) -> Option<Kind> {
        Self::ALL.get(usize::from(number)).copied()
    }

    /// Takes a name in lower case.
    pub(crate) fn of(name: &[u8]) -> Kind {
        let Some(dot) = name.iter().rposition(|&byte| byte == b'.') else {
            return Kind::Other;
        };
        if dot == 0 || name.len() - dot > 9 {
            return Kind::Other;
        }
        match &name[dot + 1..] {
            b"jpg" | b"jpeg" | b"jpe" | b"jfif" | b"png" | b"gif" | b"bmp" | b"tif" | b"tiff"
            | b"webp" | b"heic" | b"heif" | b"avif" | b"ico" | b"svg" | b"svgz" | b"dng"
            | b"cr2" | b"cr3" | b"nef" | b"arw" | b"orf" | b"rw2" | b"raf" | b"psd" | b"jxl"
            | b"jp2" => Kind::Picture,
            b"mp4" | b"mov" | b"mkv" | b"avi" | b"wmv" | b"webm" | b"m4v" | b"mpg" | b"mpeg"
            | b"mts" | b"m2ts" | b"3gp" => Kind::Movie,
            b"mp3" | b"wav" | b"flac" | b"m4a" | b"aac" | b"ogg" | b"opus" | b"wma" => Kind::Music,
            b"pdf" | b"xps" | b"oxps" => Kind::Pdf,
            b"xlsx" | b"xls" | b"xlsm" | b"xlsb" | b"ods" | b"cell" => Kind::Excel,
            b"csv" | b"tsv" | b"parquet" | b"sav" | b"dta" | b"jmp" | b"sas7bdat" | b"rds"
            | b"rdata" => Kind::Table,
            b"docx" | b"doc" | b"docm" | b"dot" | b"dotx" | b"dotm" | b"odt" | b"rtf" | b"epub" => {
                Kind::Word
            }
            b"pptx" | b"ppt" | b"pptm" | b"pps" | b"ppsx" | b"ppsm" | b"potx" | b"odp" | b"key" => {
                Kind::Slides
            }
            b"hwp" | b"hwpx" | b"hwt" => Kind::Hangul,
            b"txt" | b"md" | b"markdown" | b"log" | b"ini" | b"cfg" | b"conf" | b"bib" | b"ris"
            | b"nbib" | b"enw" | b"tex" | b"fasta" | b"fa" | b"fastq" | b"gff" | b"gtf"
            | b"vcf" | b"nex" => Kind::Text,
            b"py" | b"ipynb" | b"r" | b"rmd" | b"qmd" | b"rs" | b"js" | b"ts" | b"tsx" | b"jsx"
            | b"json" | b"jsonl" | b"toml" | b"yaml" | b"yml" | b"xml" | b"html" | b"htm"
            | b"css" | b"c" | b"h" | b"cpp" | b"hpp" | b"cs" | b"java" | b"kt" | b"go" | b"rb"
            | b"php" | b"sql" | b"sh" | b"ps1" | b"psm1" | b"bat" | b"cmd" | b"ahk" | b"lua"
            | b"m" | b"jl" | b"sas" | b"do" | b"swift" => Kind::Code,
            b"zip" | b"7z" | b"rar" | b"tar" | b"tgz" | b"gz" | b"bz2" | b"xz" | b"zst"
            | b"alz" | b"egg" | b"iso" | b"cab" | b"cbz" | b"jar" | b"apk" | b"jwpub" => {
                Kind::Archive
            }
            b"exe" | b"msi" | b"msix" | b"appx" | b"dll" | b"sys" | b"com" | b"scr" => {
                Kind::Program
            }
            b"lnk" | b"url" | b"website" => Kind::Shortcut,
            b"ttf" | b"otf" | b"ttc" | b"woff" | b"woff2" => Kind::Font,
            _ => Kind::Other,
        }
    }
}

/// A set of kinds. The empty set asks for nothing in particular and lets everything through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kinds(u32);

impl Kinds {
    pub fn of(kinds: &[Kind]) -> Kinds {
        kinds.iter().fold(Kinds(0), |set, &kind| set.with(kind))
    }

    pub fn with(self, kind: Kind) -> Kinds {
        Kinds(self.0 | 1 << kind as u32)
    }

    pub fn union(self, other: Kinds) -> Kinds {
        Kinds(self.0 | other.0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, kind: Kind) -> bool {
        self.0 & 1 << kind as u32 != 0
    }

    /// The kind, when there is exactly one.
    pub fn only(self) -> Option<Kind> {
        (self.0.count_ones() == 1)
            .then(|| Kind::from_number(self.0.trailing_zeros() as u8))
            .flatten()
    }

    pub(crate) fn bits(self) -> u32 {
        self.0
    }

    pub(crate) fn from_bits(bits: u32) -> Kinds {
        Kinds(bits)
    }
}
