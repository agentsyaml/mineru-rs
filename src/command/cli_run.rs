use super::{
    Cli, CommandCallback, CommandEvent, RunContext, RunOptions, RunOverrides, cli_command,
    cli_overrides::{cli_core_overrides, cli_service_overrides},
    execution::run_core,
    model_cli, official_cli,
    output::CliOutput,
    plain, rich,
};
use crate::ProgressEvent;
use clap::{FromArgMatches, error::ErrorKind};
use std::{
    ffi::OsString,
    io::IsTerminal,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[doc(hidden)]
pub async fn run_cli(argv: Vec<OsString>, context: RunContext) -> i32 {
    if argv.first().and_then(|value| value.to_str()) == Some("official") {
        return official_cli::run(argv).await;
    }
    if argv.first().and_then(|value| value.to_str()) == Some("models") {
        return model_cli::run(argv).await;
    }
    let args = std::iter::once(OsString::from("mineru")).chain(argv);
    // Same as `Cli::try_parse_from`, but on the styled command so help/version/errors
    // all render with the uv-style palette (ColorChoice::Auto: TTY-only coloring).
    let (options, overrides, cli_log_level) = match cli_command()
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches))
    {
        Ok(cli) => {
            if cli
                .api_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
            {
                eprintln!(
                    "warning: --api-key is visible in the process list and shell history; prefer MINERU_VL_API_KEY"
                );
            }
            let overrides = RunOverrides {
                document_limits: crate::DocumentLimitOverrides {
                    max_input_bytes: cli.max_input_bytes.clone(),
                    max_encoded_document_bytes: cli.max_encoded_document_bytes.clone(),
                    max_output_bytes: cli.max_output_bytes.clone(),
                },
                core: match cli_core_overrides(&cli) {
                    Ok(core) => core,
                    Err(error) => {
                        eprintln!("{error}");
                        return 1;
                    }
                },
                service: match cli_service_overrides(&cli) {
                    Ok(service) => service,
                    Err(error) => {
                        eprintln!("{error}");
                        return 1;
                    }
                },
            };
            let log_level = cli.log_level.clone();
            (RunOptions::from(cli), overrides, log_level)
        }
        Err(error) => {
            let code = if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) {
                0
            } else {
                2
            };
            let _ = error.print();
            return code;
        }
    };
    // Explicit CLI wins over the frozen environment, which wins over the compiled default.
    let level_value = cli_log_level
        .map(OsString::from)
        .or_else(|| context.environment.os("MINERU_LOG_LEVEL"));
    let level = match plain::LogLevel::parse(level_value) {
        Ok(level) => level,
        Err(error) => {
            eprintln!("{error}");
            return 1;
        }
    };
    let policy = rich::Policy::select(std::io::stderr().is_terminal(), &context.environment);
    let output = CliOutput::new(level, policy);
    let typed_failure = Arc::new(AtomicBool::new(false));
    let events: CommandCallback = {
        let output = output.command_callback();
        let typed_failure = Arc::clone(&typed_failure);
        Arc::new(move |event| {
            if matches!(
                &event,
                CommandEvent::Progress {
                    event: ProgressEvent::DocumentFailed { .. } | ProgressEvent::ApiFailed { .. },
                    ..
                }
            ) {
                typed_failure.store(true, Ordering::Relaxed);
            }
            output(event);
        })
    };
    let context = context.with_output(Arc::clone(&events), output.warning_callback());
    let result = run_core(
        options,
        &context,
        overrides,
        events.clone(),
        output.warning_callback(),
    )
    .await;
    if let Err(error) = &result
        && !typed_failure.load(Ordering::Relaxed)
    {
        output.fail(&error.to_string());
    }
    events(if result.is_ok() {
        CommandEvent::RunCompleted
    } else {
        CommandEvent::RunFailed {
            message: result.as_ref().unwrap_err().to_string(),
        }
    });
    output.finish();
    if result.is_ok() { 0 } else { 1 }
}
