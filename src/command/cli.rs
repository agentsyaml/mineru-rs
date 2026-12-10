use super::{OfficialWorkerMode, RunOptions};
use clap::{ArgAction, CommandFactory, Parser};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    about = "Parse PDF, image, and Office documents with VLM-HTTP backends, use the official MinerU 4.4.3 Hybrid worker directly, or parse AnyDoc-supported inputs through the bundled Rust helper with backend=local.",
    version,
    disable_version_flag = true,
    after_help = "Environment:\n  MINERU_VL_SERVER              MinerU VLM service base URL, e.g. https://host/v1\n  MINERU_VL_MODEL_NAME          model id served by that endpoint\n  MINERU_VL_API_KEY             Bearer token; preferred over --api-key\n\nFull reference: docs/usage.md"
)]
pub struct Cli {
    #[arg(short = 'v', long, action = ArgAction::Version)]
    pub(super) version: Option<bool>,
    #[arg(short = 'p', long)]
    pub(super) path: PathBuf,
    #[arg(short = 'o', long)]
    pub(super) output: PathBuf,
    #[arg(long)]
    pub(super) api_url: Option<String>,
    #[arg(long)]
    pub(super) api_key: Option<String>,
    #[arg(short = 'm', long, value_parser = ["auto", "txt", "ocr"], default_value = "auto")]
    pub(super) method: String,
    #[arg(short = 'b', long, value_parser = ["vlm-http-client", "hybrid-http-client", "local"], default_value = "vlm-http-client")]
    pub(super) backend: String,
    #[arg(long, value_parser = ["medium", "high", "xhigh"], default_value = "medium")]
    pub(super) effort: String,
    #[arg(
        long,
        value_parser = ["flash", "basic", "standard", "advanced"],
        help = "Upstream parse tier; overrides the --effort compatibility alias"
    )]
    pub(super) tier: Option<String>,
    #[arg(
        long,
        value_parser = ["auto", "light", "full"],
        help = "Legacy 3.4.5 model stack; rejected by the official MinerU 4.4.3 hybrid lane"
    )]
    pub(super) model_stack: Option<String>,
    #[arg(long, value_parser = ["per-document", "persistent"])]
    pub(super) official_worker_mode: Option<String>,
    #[arg(long)]
    pub(super) official_python: Option<PathBuf>,
    #[arg(long)]
    pub(super) official_model_dir: Option<PathBuf>,
    #[arg(long)]
    pub(super) official_config: Option<PathBuf>,
    #[arg(short = 'l', long, value_parser = ["ch", "ch_server", "korean", "ta", "te", "ka", "th", "el", "arabic", "east_slavic", "cyrillic", "devanagari", "en", "japan", "chinese_cht", "latin"], default_value = "ch")]
    pub(super) lang: String,
    #[arg(short = 'u', long)]
    pub(super) url: Option<String>,
    #[arg(short = 's', long, default_value_t = 0, help = "Zero-based first page")]
    pub(super) start: usize,
    #[arg(short = 'e', long, help = "Zero-based inclusive last page")]
    pub(super) end: Option<usize>,
    #[arg(short = 'f', long, action = ArgAction::Set)]
    pub(super) formula: Option<bool>,
    #[arg(short = 't', long, action = ArgAction::Set)]
    pub(super) table: Option<bool>,
    #[arg(long, action = ArgAction::Set)]
    pub(super) image_analysis: Option<bool>,
    #[arg(long, action = ArgAction::Set)]
    pub(super) client_side_output_generation: Option<bool>,
    #[arg(long)]
    pub(super) max_input_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_encoded_document_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_output_bytes: Option<String>,
    #[arg(long)]
    pub(super) log_level: Option<String>,
    #[arg(long)]
    pub(super) processing_window_size: Option<String>,
    #[arg(long)]
    pub(super) page_concurrency: Option<String>,
    #[arg(long)]
    pub(super) concurrency_model: Option<String>,
    #[arg(long)]
    pub(super) render_workers: Option<String>,
    #[arg(long)]
    pub(super) render_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) max_pdf_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_pages: Option<String>,
    #[arg(long)]
    pub(super) max_page_pixels: Option<String>,
    #[arg(long)]
    pub(super) max_rendered_image_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_in_flight_image_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_raw_output_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_layout_blocks_per_page: Option<String>,
    #[arg(long)]
    pub(super) max_semantic_requests_per_page: Option<String>,
    #[arg(long)]
    pub(super) batch_size: Option<String>,
    #[arg(long)]
    pub(super) max_encoded_request_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_encoded_batch_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_total_asset_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_staged_text_bytes: Option<String>,
    #[arg(long)]
    pub(super) total_deadline_seconds: Option<String>,
    #[arg(long)]
    pub(super) http_max_concurrency: Option<String>,
    #[arg(long)]
    pub(super) http_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) connect_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) http_max_keepalive_connections: Option<String>,
    #[arg(long)]
    pub(super) http_keepalive_expiry_seconds: Option<String>,
    #[arg(long)]
    pub(super) http_max_retries: Option<String>,
    #[arg(long)]
    pub(super) http_retry_backoff_factor: Option<String>,
    #[arg(long)]
    pub(super) max_remote_image_bytes: Option<String>,
    #[arg(long)]
    pub(super) max_decoded_pixels: Option<String>,
    #[arg(long)]
    pub(super) max_images_per_request: Option<String>,
    #[arg(long)]
    pub(super) max_redirects: Option<String>,
    #[arg(long)]
    pub(super) http_max_response_bytes: Option<String>,
    /// Retry buffered official PDF layout/semantic replies at warmer temperatures.
    #[arg(
        long,
        action = ArgAction::Set,
        num_args = 0..=1,
        default_missing_value = "true",
        require_equals = true,
        value_name = "true|false"
    )]
    pub(super) temperature_retry: Option<bool>,
    #[arg(long)]
    pub(super) vlm_debug: Option<bool>,
    #[arg(long, action = ArgAction::Set)]
    pub(super) vlm_text_before_image: Option<bool>,
    #[arg(long, action = ArgAction::Set)]
    pub(super) vlm_allow_truncated_content: Option<bool>,
    #[arg(long, action = ArgAction::Set)]
    pub(super) vlm_allow_remote_images: Option<bool>,
    #[arg(long, action = ArgAction::Set)]
    pub(super) vlm_allow_private_remote_images: Option<bool>,
    #[arg(long)]
    pub(super) api_max_concurrent_requests: Option<String>,
    #[arg(long)]
    pub(super) task_result_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) task_result_download_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) api_connect_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) api_acquisition_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) api_send_timeout_seconds: Option<String>,
    #[arg(long)]
    pub(super) api_poll_interval_seconds: Option<String>,
    #[arg(long)]
    pub(super) archive_max_entries: Option<String>,
    #[arg(long)]
    pub(super) archive_max_ratio: Option<String>,
    #[arg(long)]
    pub(super) zip_scan_central_cap: Option<String>,
    #[arg(long)]
    pub(super) zip_scan_name_cap: Option<String>,
    #[arg(long)]
    pub(super) zip_scan_depth_cap: Option<String>,
    #[arg(long)]
    pub(super) zip_scan_total_name_cap: Option<String>,
    #[arg(long)]
    pub(super) zip_scan_total_component_cap: Option<String>,
    #[arg(long)]
    pub(super) ooxml_archive_bytes: Option<String>,
    #[arg(long)]
    pub(super) ooxml_expanded_bytes: Option<String>,
    #[arg(long)]
    pub(super) ooxml_xml_entry_bytes: Option<String>,
    #[arg(long)]
    pub(super) ooxml_xml_total_bytes: Option<String>,
    #[arg(long)]
    pub(super) ooxml_ratio: Option<String>,
    #[arg(long)]
    pub(super) ooxml_xml_depth: Option<String>,
    #[arg(long)]
    pub(super) ooxml_xml_events: Option<String>,
    #[arg(long)]
    pub(super) ooxml_xml_attributes: Option<String>,
    #[arg(long)]
    pub(super) ooxml_xml_namespaces: Option<String>,
    #[arg(long)]
    pub(super) office_input_bytes: Option<String>,
    #[arg(long)]
    pub(super) office_output_bytes: Option<String>,
    #[arg(long)]
    pub(super) office_stderr_bytes: Option<String>,
    #[arg(long)]
    pub(super) office_wall_seconds: Option<String>,
    #[arg(long)]
    pub(super) office_cpu_seconds: Option<String>,
    #[arg(long)]
    pub(super) office_nofile: Option<String>,
    #[arg(long)]
    pub(super) office_address_space_bytes: Option<String>,
    #[arg(long)]
    pub(super) office_active_process_limit: Option<String>,
    #[arg(long)]
    pub(super) office_process_memory_bytes: Option<String>,
    #[arg(long)]
    pub(super) office_job_memory_bytes: Option<String>,
    #[arg(long)]
    pub(super) office_process_time_seconds: Option<String>,
    #[arg(long)]
    pub(super) office_job_time_seconds: Option<String>,
}

/// uv-style layered help palette: bold bright-green usage line, bold cyan section
/// headers (Usage/Arguments/Options), bright-green flag names, italic gray
/// placeholders. Everything else keeps clap's default `Styles::styled()` palette
/// (e.g. bold red errors), so `error.print()` stays readable too.
fn cli_styles() -> clap::builder::Styles {
    use clap::builder::styling::{AnsiColor, Style, Styles};
    Styles::styled()
        .usage(
            Style::new()
                .bold()
                .fg_color(Some(AnsiColor::BrightGreen.into())),
        )
        .header(
            Style::new()
                .bold()
                .fg_color(Some(AnsiColor::BrightCyan.into())),
        )
        .literal(Style::new().fg_color(Some(AnsiColor::BrightGreen.into())))
        .placeholder(
            Style::new()
                .italic()
                .fg_color(Some(AnsiColor::BrightBlack.into())),
        )
}

/// The mineru CLI `clap::Command` with the uv-style help/error palette applied.
/// `ColorChoice` stays `Auto`: TTYs get color, piped output stays plain.
pub fn cli_command() -> clap::Command {
    Cli::command().styles(cli_styles())
}

impl From<Cli> for RunOptions {
    fn from(cli: Cli) -> Self {
        let model_stack_explicit = cli.model_stack.is_some();
        let client_side_output_generation_explicit = cli.client_side_output_generation.is_some();
        Self {
            path: cli.path,
            output: cli.output,
            api_url: cli.api_url,
            api_key: cli.api_key,
            method: cli.method,
            backend: cli.backend,
            tier: cli.tier,
            effort: cli.effort,
            model_stack: cli.model_stack.unwrap_or_else(|| "auto".into()),
            model_stack_explicit,
            official_worker_mode: cli.official_worker_mode.as_deref().map(|value| {
                OfficialWorkerMode::parse(value).expect("clap constrained worker mode")
            }),
            official_python: cli.official_python,
            official_model_dir: cli.official_model_dir,
            official_config: cli.official_config,
            lang: cli.lang,
            url: cli.url,
            start: cli.start,
            end: cli.end,
            formula: cli.formula.unwrap_or(true),
            table: cli.table.unwrap_or(true),
            image_analysis: cli.image_analysis.unwrap_or(true),
            client_side_output_generation: cli.client_side_output_generation.unwrap_or(false),
            client_side_output_generation_explicit,
        }
    }
}
