mod official;
mod overrides;
mod shutdown;
mod startup;
#[cfg(test)]
mod tests;

use clap::Parser;
use mineru::DocumentLimitPolicy;
use mineru::command::plain::{EventSink, LogLevel};
use mineru::command::service;
use mineru::vlm_api::ServiceConfig;
use shutdown::shutdown;
use startup::startup_config;
use std::sync::Arc;
use std::{
    io::{IsTerminal, stderr},
    net::IpAddr,
    path::PathBuf,
    process::ExitCode,
};

#[derive(Parser)]
#[command(about = "MinerU mixed vlm-http-client task service")]
struct Args {
    #[command(flatten)]
    official: official::OfficialArgs,
    #[arg(long, default_value = "127.0.0.1")]
    host: IpAddr,
    #[arg(long, default_value_t = 8000)]
    port: u16,
    #[arg(long)]
    output_root: Option<PathBuf>,
    #[arg(long)]
    concurrency: Option<String>,
    #[arg(long)]
    shutdown_on_stdin_eof: bool,
    /// Explicitly allow binding a non-loopback address (default: only loopback is permitted).
    #[arg(long, action = clap::ArgAction::Set)]
    public_bind_exposed: Option<bool>,
    /// Explicitly allow VLM HTTP requests from non-loopback clients on a public listener.
    #[arg(long, action = clap::ArgAction::Set)]
    allow_public_http_client: Option<bool>,
    #[arg(long)]
    max_input_bytes: Option<String>,
    #[arg(long)]
    max_encoded_document_bytes: Option<String>,
    #[arg(long)]
    max_output_bytes: Option<String>,
    #[arg(long)]
    official_page_concurrency: Option<String>,
    #[arg(long)]
    processing_window_size: Option<String>,
    #[arg(long)]
    render_workers: Option<String>,
    #[arg(long)]
    render_timeout_seconds: Option<String>,
    #[arg(long, action = clap::ArgAction::Set)]
    formula: Option<bool>,
    #[arg(long, action = clap::ArgAction::Set)]
    table: Option<bool>,
    #[arg(long, action = clap::ArgAction::Set)]
    image_analysis: Option<bool>,
    /// VLM HTTP client debug flag resolved once at startup (frozen env `MINERU_VL_DEBUG_ENABLE`).
    #[arg(long, action = clap::ArgAction::Set)]
    vlm_debug: Option<bool>,
    /// VLM transport text-before-image (frozen env `MINERU_VLM_TEXT_BEFORE_IMAGE`).
    #[arg(long, action = clap::ArgAction::Set)]
    vlm_text_before_image: Option<bool>,
    /// VLM transport truncated-content allowance (frozen env `MINERU_VLM_ALLOW_TRUNCATED_CONTENT`).
    #[arg(long, action = clap::ArgAction::Set)]
    vlm_allow_truncated_content: Option<bool>,
    /// VLM transport remote-image allowance (frozen env `MINERU_VLM_ALLOW_REMOTE_IMAGES`).
    #[arg(long, action = clap::ArgAction::Set)]
    vlm_allow_remote_images: Option<bool>,
    /// VLM transport private-remote-image allowance (frozen env `MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES`).
    #[arg(long, action = clap::ArgAction::Set)]
    vlm_allow_private_remote_images: Option<bool>,
    #[arg(long)]
    task_retention_seconds: Option<String>,
    #[arg(long)]
    task_cleanup_interval_seconds: Option<String>,
    #[arg(long)]
    record_cap: Option<String>,
    #[arg(long)]
    file_cap: Option<String>,
    #[arg(long)]
    body_cap: Option<String>,
    #[arg(long)]
    text_cap: Option<String>,
    #[arg(long)]
    text_total_cap: Option<String>,
    #[arg(long)]
    form_fields_cap: Option<String>,
    #[arg(long)]
    office_input_bytes: Option<String>,
    #[arg(long)]
    office_output_bytes: Option<String>,
    #[arg(long)]
    office_stderr_bytes: Option<String>,
    #[arg(long)]
    office_wall_seconds: Option<String>,
    #[arg(long)]
    office_cpu_seconds: Option<String>,
    #[arg(long)]
    office_nofile: Option<String>,
    #[arg(long)]
    office_address_space_bytes: Option<String>,
    #[arg(long)]
    office_active_process_limit: Option<String>,
    #[arg(long)]
    office_process_memory_bytes: Option<String>,
    #[arg(long)]
    office_job_memory_bytes: Option<String>,
    #[arg(long)]
    office_process_time_seconds: Option<String>,
    #[arg(long)]
    office_job_time_seconds: Option<String>,
    #[arg(long)]
    ooxml_archive_bytes: Option<String>,
    #[arg(long)]
    ooxml_expanded_bytes: Option<String>,
    #[arg(long)]
    ooxml_xml_entry_bytes: Option<String>,
    #[arg(long)]
    ooxml_xml_total_bytes: Option<String>,
    #[arg(long)]
    ooxml_ratio: Option<String>,
    #[arg(long)]
    ooxml_xml_depth: Option<String>,
    #[arg(long)]
    ooxml_xml_events: Option<String>,
    #[arg(long)]
    ooxml_xml_attributes: Option<String>,
    #[arg(long)]
    ooxml_xml_namespaces: Option<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let level = match LogLevel::from_env() {
        Ok(level) => level,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let is_tty = stderr().is_terminal();
    let sink = Arc::new(EventSink::new(stderr(), is_tty, level));
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let env = startup_config(&args)?;
        if !args.host.is_loopback() && !env.public_bind_exposed {
            return Err("--host must be a loopback IP address".into());
        }
        let official_runtime = args.official.runtime()?;
        let config = ServiceConfig::new(
            env.concurrency,
            env.output_root,
            env.route,
            env.formula,
            env.table,
        )?
        .official_page_concurrency(env.official_page_concurrency)?
        .concurrency_model(env.concurrency_model)
        .document_limits(env.document_limits)
        .http_config(env.http)
        .temperature_retry(env.temperature_retry)
        .image_analysis(env.image_analysis)
        .public_policy(env.public_bind_exposed, env.allow_public_http_client)
        .task_lifecycle(
            env.service.task_retention,
            env.service.task_cleanup_interval,
        )?
        .service_policy(env.service)
        .progress_callback(sink.callback());
        let shutdown = shutdown(env.shutdown_on_stdin_eof);
        Ok(tokio::runtime::Runtime::new()?.block_on(async move {
            let listener = tokio::net::TcpListener::bind((args.host, args.port)).await?;
            match official_runtime {
                Some(runtime) => {
                    mineru::vlm_api::ServiceBuilder::new(config)
                        .with_official_runtime(runtime)
                        .serve(listener, shutdown)
                        .await
                }
                None => mineru::vlm_api::serve(listener, config, shutdown).await,
            }
        })?)
    })();
    if let Err(error) = &result {
        sink.fail(&error.to_string());
    }
    sink.finish();
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

struct StartupEnv {
    output_root: PathBuf,
    concurrency: usize,
    official_page_concurrency: usize,
    concurrency_model: mineru::ConcurrencyModel,
    public_bind_exposed: bool,
    allow_public_http_client: bool,
    shutdown_on_stdin_eof: bool,
    route: mineru::OfficialPdfOptions,
    http: mineru::VlmHttpConfig,
    temperature_retry: bool,
    formula: Option<bool>,
    table: Option<bool>,
    image_analysis: Option<bool>,
    document_limits: DocumentLimitPolicy,
    service: service::ResolvedService,
}
