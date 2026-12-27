//! Extension -> category classification table (docs/SPEC.md, "Classification").

use std::path::Path;

/// One of the fixed classification buckets a file can land in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Photo,
    Video,
    Document,
    Audio,
    Archive,
    Code,
    Design,
    Font,
    Ebook,
    Installer,
    Other,
}

impl Category {
    /// Every category, so a caller can go through all category folders.
    pub const ALL: [Category; 11] = [
        Category::Photo,
        Category::Video,
        Category::Document,
        Category::Audio,
        Category::Archive,
        Category::Code,
        Category::Design,
        Category::Font,
        Category::Ebook,
        Category::Installer,
        Category::Other,
    ];

    /// The directory name used for this category in `--mode folder`.
    #[must_use]
    pub fn dir_name(self) -> &'static str {
        match self {
            Category::Photo => "photo",
            Category::Video => "video",
            Category::Document => "document",
            Category::Audio => "audio",
            Category::Archive => "archive",
            Category::Code => "code",
            Category::Design => "design",
            Category::Font => "font",
            Category::Ebook => "ebook",
            Category::Installer => "installer",
            Category::Other => "other",
        }
    }
}

/// Classify a file by its extension (case-insensitive), per docs/SPEC.md's
/// classification table. A file whose extension does not match any entry
/// (including one with no extension at all) classifies as `Category::Other`.
#[must_use]
pub fn classify(path: &Path) -> Category {
    let Some(ext) = path.extension() else {
        return Category::Other;
    };
    let ext = ext.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "heic" | "heif" | "tiff"
        | "tif" | "ico" => Category::Photo,
        "mp4" | "mov" | "avi" | "mkv" | "webm" | "flv" | "wmv" | "m4v" | "mpg" | "mpeg" => {
            Category::Video
        }
        "pdf" | "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "txt" | "md" | "rtf" | "odt"
        | "csv" => Category::Document,
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" => Category::Audio,
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" => Category::Archive,
        "py" | "js" | "ts" | "jsx" | "tsx" | "html" | "css" | "json" | "go" | "rs" | "c"
        | "cpp" | "h" | "hpp" | "java" | "sh" | "yaml" | "yml" | "sql" | "php" | "rb" | "swift"
        | "kt" => Category::Code,
        "psd" | "ai" | "sketch" | "fig" | "xd" | "aseprite" | "ase" | "blend" | "indd" => {
            Category::Design
        }
        "ttf" | "otf" | "woff" | "woff2" => Category::Font,
        "epub" | "mobi" | "azw3" => Category::Ebook,
        "exe" | "msi" | "dmg" | "pkg" | "deb" | "appimage" | "apk" => Category::Installer,
        _ => Category::Other,
    }
}
