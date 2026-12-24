//! File-type groups. The order is fixed: colours follow the group, never its rank.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Category {
    Video = 0,
    Archive,
    Image,
    Document,
    Audio,
    Code,
    App,
    System,
    Other,
}

pub const CATEGORY_COUNT: usize = 9;

impl Category {
    pub const ALL: [Category; CATEGORY_COUNT] = [
        Category::Video,
        Category::Archive,
        Category::Image,
        Category::Document,
        Category::Audio,
        Category::Code,
        Category::App,
        Category::System,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Video => "Video",
            Category::Archive => "Archives",
            Category::Image => "Images",
            Category::Document => "Documents",
            Category::Audio => "Audio",
            Category::Code => "Code and data",
            Category::App => "Apps",
            Category::System => "System and disk images",
            Category::Other => "Other",
        }
    }

    /// The word used in the `type:` filter.
    pub fn keyword(self) -> &'static str {
        match self {
            Category::Video => "video",
            Category::Archive => "archive",
            Category::Image => "image",
            Category::Document => "document",
            Category::Audio => "audio",
            Category::Code => "code",
            Category::App => "app",
            Category::System => "system",
            Category::Other => "other",
        }
    }

    pub fn from_keyword(word: &str) -> Option<Category> {
        let word = word.trim_end_matches('s');
        Category::ALL.into_iter().find(|c| c.keyword() == word).or(match word {
            "movie" => Some(Category::Video),
            "photo" | "picture" => Some(Category::Image),
            "music" | "sound" => Some(Category::Audio),
            "doc" | "text" => Some(Category::Document),
            "zip" => Some(Category::Archive),
            "data" => Some(Category::Code),
            "exe" | "program" => Some(Category::App),
            _ => None,
        })
    }

    /// `ext` must be lower case and without the dot.
    pub fn from_ext(ext: &str) -> Category {
        match ext {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "flv" | "3gp" | "m2ts"
            | "mts" | "vob" | "ogv" | "braw" | "insv" => Category::Video,
            "zip" | "rar" | "7z" | "gz" | "tar" | "xz" | "bz2" | "zst" | "tgz" | "cab" | "lz4" | "jar" | "whl"
            | "nupkg" | "crate" | "apk" | "ipa" | "pak" | "br" => Category::Archive,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "tif" | "tiff" | "raw" | "dng"
            | "cr2" | "cr3" | "nef" | "arw" | "psd" | "svg" | "ico" | "avif" | "aae" | "xcf" | "ai" | "exr" | "hdr"
            | "dds" | "tga" => Category::Image,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf" | "odt" | "ods" | "odp"
            | "epub" | "mobi" | "csv" | "one" | "pst" | "ost" | "eml" | "msg" | "tex" => Category::Document,
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "aiff" | "mid" | "aup3" | "als" => {
                Category::Audio
            }
            "rs" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt" | "go" | "py" | "pyc" | "js" | "mjs"
            | "cjs" | "ts" | "tsx" | "jsx" | "html" | "css" | "scss" | "json" | "xml" | "yaml" | "yml" | "toml"
            | "sql" | "db" | "sqlite" | "sqlite3" | "ldb" | "sh" | "ps1" | "bat" | "rb" | "php" | "swift" | "ipynb"
            | "map" | "o" | "a" | "obj" | "rlib" | "rmeta" | "pdb" | "lib" | "parquet" | "npy" | "gguf"
            | "safetensors" | "onnx" | "pt" | "pack" | "idx" | "vue" | "lua" => Category::Code,
            "exe" | "dll" | "msi" | "msix" | "appx" | "msixbundle" | "appxbundle" | "node" | "pyd" | "so" | "ocx"
            | "com" | "scr" | "msp" | "dylib" | "pkg" => Category::App,
            "sys" | "iso" | "dmg" | "sparseimage" | "plist" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "img"
            | "wim" | "esd" | "swm" | "bin" | "dat" | "dmp" | "etl" | "evtx" | "log" | "tmp" | "bak" | "cat"
            | "mum" | "manifest" | "inf" | "drv" | "ttf" | "ttc" | "otf" | "mui" | "cache" | "swp" | "efi" => {
                Category::System
            }
            _ => Category::Other,
        }
    }
}
