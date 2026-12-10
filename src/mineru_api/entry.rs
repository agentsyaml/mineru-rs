use super::runner;
use super::{RemoteApiDocument, RemoteApiEnv, RemoteApiFailure, RemoteApiOptions};

use std::path::PathBuf;

#[doc(hidden)]
pub(crate) async fn run_remote_api_documents_scoped_with_workers_and_policy(
    documents: Vec<RemoteApiDocument>,
    output: PathBuf,
    api_url: String,
    options: RemoteApiOptions,
    env: RemoteApiEnv,
    events: Option<crate::command::CommandCallback>,
    office: crate::OfficeWorkers,
    policy: crate::DocumentLimitPolicy,
    response_cap: usize,
    service: crate::command::service::ResolvedService,
) -> Result<Vec<RemoteApiFailure>, String> {
    runner::run_documents_scoped_with_workers(
        documents,
        &output,
        &api_url,
        options,
        env,
        events,
        office,
        policy,
        response_cap,
        service,
    )
    .await
}
