use super::{
    CommandCallback, CommandEvent, RunContext, RunError, RunOptions, RunOverrides, RunReport,
    TEXT_CAP, WARNING_CAP, direct, env, execution::run_core,
};
use crate::{ProgressCallback, ProgressEvent, sanitize_event_text};
use std::sync::{Arc, Mutex};

pub async fn run(options: RunOptions) -> Result<RunReport, RunError> {
    run_with_context(options, RunContext::process_default()?).await
}

/// Executes a high-level command using the explicit context.
pub async fn run_with_context(
    options: RunOptions,
    context: RunContext,
) -> Result<RunReport, RunError> {
    let collected = Arc::new(Mutex::new(WarningCollector::default()));
    let events = combined_command_events(
        context.events.clone(),
        context.command_events.clone(),
        Arc::clone(&collected),
    );
    let warnings = combined_warnings(context.warnings.clone(), Arc::clone(&collected));
    // The public entry treats `RunOptions` boolean fields as explicit inputs with the same
    // strict default -> frozen environment -> explicit precedence as the canonical CLI.
    let overrides = RunOverrides {
        core: env::CoreOverrides {
            formula: Some(options.formula),
            table: Some(options.table),
            image_analysis: Some(options.image_analysis),
            ..Default::default()
        },
        ..Default::default()
    };
    run_core(options, &context, overrides, events, warnings).await?;
    Ok(RunReport {
        warnings: collected
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .warnings
            .clone(),
    })
}

#[derive(Default)]
pub(super) struct WarningCollector {
    pub(super) warnings: Vec<String>,
    pub(super) truncated: bool,
}

impl WarningCollector {
    pub(super) fn push(&mut self, source: &str, message: &str) {
        if self.warnings.len() < WARNING_CAP {
            self.warnings.push(sanitize_event_text(
                &format!("{source}: {message}"),
                TEXT_CAP,
            ));
        } else if !self.truncated {
            self.truncated = true;
            self.warnings.push("warnings truncated".into());
        }
    }
}

fn combined_warnings(
    output: Option<direct::WarningCallback>,
    collected: Arc<Mutex<WarningCollector>>,
) -> direct::WarningCallback {
    Arc::new(move |source, message| {
        collected
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(source, message);
        if let Some(output) = &output {
            output(source, message);
        }
    })
}

fn combined_command_events(
    unscoped_output: Option<ProgressCallback>,
    command_output: Option<CommandCallback>,
    collected: Arc<Mutex<WarningCollector>>,
) -> CommandCallback {
    Arc::new(move |command_event| {
        if let CommandEvent::Progress { event, .. } = &command_event {
            match event {
                ProgressEvent::OfficeWarning { document, message } => collected
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(&format!("office warning: {document}"), message),
                ProgressEvent::VlmWarning { message } => collected
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push("vlm warning", message),
                ProgressEvent::ApiWarning { label, message } => collected
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(&format!("api warning: {label}"), message),
                _ => {}
            }
            if let Some(output) = &unscoped_output {
                output(event.clone());
            }
        }
        if let Some(output) = &command_output {
            output(command_event);
        }
    })
}
