#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentKind {
    Pdf,
    Png,
    Jpeg,
    Jpg,
    Jp2,
    Webp,
    Gif,
    Bmp,
    Tiff,
    Docx,
    Pptx,
    Xlsx,
    Doc,
    Ppt,
    Xls,
    Odt,
    Rtf,
    Epub,
    Ods,
    Odp,
    Csv,
}
impl DocumentKind {
    /// Returns the closed set of input types accepted by the local runners.
    pub fn from_suffix(suffix: &str) -> Option<Self> {
        if suffix.eq_ignore_ascii_case("pdf") {
            Some(Self::Pdf)
        } else if suffix.eq_ignore_ascii_case("png") {
            Some(Self::Png)
        } else if suffix.eq_ignore_ascii_case("jpeg") {
            Some(Self::Jpeg)
        } else if suffix.eq_ignore_ascii_case("jpg") {
            Some(Self::Jpg)
        } else if suffix.eq_ignore_ascii_case("jp2") {
            Some(Self::Jp2)
        } else if suffix.eq_ignore_ascii_case("webp") {
            Some(Self::Webp)
        } else if suffix.eq_ignore_ascii_case("gif") {
            Some(Self::Gif)
        } else if suffix.eq_ignore_ascii_case("bmp") {
            Some(Self::Bmp)
        } else if suffix.eq_ignore_ascii_case("tiff") {
            Some(Self::Tiff)
        } else if suffix.eq_ignore_ascii_case("docx") {
            Some(Self::Docx)
        } else if suffix.eq_ignore_ascii_case("pptx") {
            Some(Self::Pptx)
        } else if suffix.eq_ignore_ascii_case("xlsx") {
            Some(Self::Xlsx)
        } else if suffix.eq_ignore_ascii_case("doc") {
            Some(Self::Doc)
        } else if suffix.eq_ignore_ascii_case("ppt") {
            Some(Self::Ppt)
        } else if suffix.eq_ignore_ascii_case("xls") {
            Some(Self::Xls)
        } else if suffix.eq_ignore_ascii_case("odt") {
            Some(Self::Odt)
        } else if suffix.eq_ignore_ascii_case("rtf") {
            Some(Self::Rtf)
        } else if suffix.eq_ignore_ascii_case("epub") {
            Some(Self::Epub)
        } else if suffix.eq_ignore_ascii_case("ods") {
            Some(Self::Ods)
        } else if suffix.eq_ignore_ascii_case("odp") {
            Some(Self::Odp)
        } else if suffix.eq_ignore_ascii_case("csv") {
            Some(Self::Csv)
        } else {
            None
        }
    }
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Jpg => "jpg",
            Self::Jp2 => "jp2",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Docx => "docx",
            Self::Pptx => "pptx",
            Self::Xlsx => "xlsx",
            Self::Doc => "doc",
            Self::Ppt => "ppt",
            Self::Xls => "xls",
            Self::Odt => "odt",
            Self::Rtf => "rtf",
            Self::Epub => "epub",
            Self::Ods => "ods",
            Self::Odp => "odp",
            Self::Csv => "csv",
        }
    }
    pub const fn is_office(self) -> bool {
        matches!(self, Self::Docx | Self::Pptx | Self::Xlsx)
    }
    pub const fn is_legacy_office(self) -> bool {
        matches!(
            self,
            Self::Doc
                | Self::Ppt
                | Self::Xls
                | Self::Odt
                | Self::Rtf
                | Self::Epub
                | Self::Ods
                | Self::Odp
                | Self::Csv
        )
    }
    pub const fn supports_page_range(self) -> bool {
        matches!(self, Self::Pdf)
    }
}
