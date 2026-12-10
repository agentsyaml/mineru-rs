use super::super::archive::DownloadedZip;
use super::super::http::MineruApiClient;
use super::super::{InputDocument, PlannedTask, RemoteEnv, RemoteOptions};
use crate::{ProgressCallback, ProgressEvent};
use std::sync::Arc;

pub(super) async fn stage(
    client: Arc<MineruApiClient>,
    options: &RemoteOptions,
    env: RemoteEnv,
    task: PlannedTask,
    events: Option<ProgressCallback>,
) -> Result<DownloadedZip, String> {
    let submitted = client.submit(options, &task.documents).await?;
    crate::progress_events::emit(
        &events,
        ProgressEvent::ApiSubmitted {
            label: task_label(&task),
        },
    );
    let label = task_label(&task);
    let mut last = None;
    client
        .poll(
            &submitted.status_url,
            env,
            Some(&mut |snapshot| {
                let value = (snapshot.status.clone(), snapshot.queued_ahead);
                if last.replace(value.clone()) != Some(value) {
                    match snapshot.status.as_str() {
                        "pending" => crate::progress_events::emit(
                            &events,
                            ProgressEvent::ApiPending {
                                label: label.clone(),
                                queued_ahead: snapshot.queued_ahead,
                            },
                        ),
                        "processing" => crate::progress_events::emit(
                            &events,
                            ProgressEvent::ApiProcessing {
                                label: label.clone(),
                            },
                        ),
                        _ => {}
                    }
                }
            }),
        )
        .await?;
    crate::progress_events::emit(
        &events,
        ProgressEvent::ApiDownloading {
            label: task_label(&task),
        },
    );
    client
        .download_result_zip(
            &submitted.result_url,
            &task_label(&task),
            env,
            options.archive_limits,
        )
        .await
}

pub(super) fn stems(documents: &[InputDocument]) -> Vec<String> {
    documents
        .iter()
        .map(|document| document.stem.clone())
        .collect()
}

pub(super) fn task_label(task: &PlannedTask) -> String {
    format!(
        "task#{} [{}]",
        task.index,
        stems(&task.documents).join(", ")
    )
}
