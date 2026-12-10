use super::*;

pub(crate) struct Record {
    pub(crate) sequence: u64,
    pub(crate) base_url: String,
    pub(crate) input: JobInput,
    pub(crate) state: Mutex<TaskState>,
    pub(crate) created_at: String,
}
pub(crate) struct JobInput {
    pub(crate) root: TempDir,
    pub(crate) _slot: OwnedSemaphorePermit,
    pub(crate) deadline: Instant,
    pub(crate) stem: String,
    pub(crate) canonical_filename: String,
    pub(crate) kind: DocumentKind,
    pub(crate) upload: PathBuf,
    pub(crate) options: Submit,
}
#[derive(Clone)]
pub(crate) enum TaskState {
    Pending,
    Processing {
        started_at: String,
    },
    Completed {
        result: ResultFile,
        started_at: String,
        completed_at: String,
        terminal_at: Instant,
    },
    Failed {
        error: String,
        started_at: Option<String>,
        completed_at: String,
        terminal_at: Instant,
    },
}
pub(crate) struct Submit {
    pub(crate) server_url: Option<String>,
    pub(crate) backend: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) parse_method: Option<String>,
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) formula: bool,
    pub(crate) table: bool,
    pub(crate) image: bool,
    pub(crate) kind: Option<DocumentKind>,
    pub(crate) original_filename: Option<String>,
    pub(crate) md: bool,
    pub(crate) middle: bool,
    pub(crate) model: bool,
    pub(crate) content: bool,
    pub(crate) images: bool,
    pub(crate) zip: bool,
    pub(crate) origin: bool,
    pub(crate) client_side: bool,
}
impl Default for Submit {
    fn default() -> Self {
        Self {
            server_url: None,
            backend: Some("vlm-http-client".into()),
            language: Some("ch".into()),
            effort: Some("medium".into()),
            parse_method: Some("auto".into()),
            start: 0,
            end: 99_999,
            formula: true,
            table: true,
            image: true,
            kind: None,
            original_filename: None,
            md: true,
            middle: false,
            model: false,
            content: false,
            images: false,
            zip: false,
            origin: false,
            client_side: false,
        }
    }
}
#[derive(Clone)]
pub(crate) struct ResultFile {
    pub(crate) path: PathBuf,
    pub(crate) content_type: &'static str,
    pub(crate) keepalive: Option<Arc<JobInput>>,
}
