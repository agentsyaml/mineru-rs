use std::time::Duration;

// Only the direct child is reaped. After this grace, cleanup continues detached so drain stays bounded.
pub(super) const CHILD_REAP_GRACE: Duration = Duration::from_millis(250);
#[derive(Clone, Copy)]
pub(super) enum ReapMode {
    Normal,
    #[cfg(test)]
    Timeout,
    #[cfg(test)]
    WaitError,
}
pub(super) enum ReapOutcome {
    AlreadyReaped,
    Reaped,
    Detached,
}
pub(super) async fn kill_and_reap(
    mut child: tokio::process::Child,
    #[cfg_attr(not(unix), allow(unused_variables))] process_group: Option<u32>,
    already_reaped: bool,
    mode: ReapMode,
) -> ReapOutcome {
    #[cfg(unix)]
    kill_process_group(process_group);
    let _ = child.start_kill();
    if already_reaped {
        return ReapOutcome::AlreadyReaped;
    }
    let reaped = tokio::time::timeout(CHILD_REAP_GRACE, async {
        #[cfg(test)]
        match mode {
            ReapMode::Timeout => return std::future::pending().await,
            ReapMode::WaitError => return Err(std::io::Error::other("test wait error")),
            ReapMode::Normal => {}
        }
        #[cfg(not(test))]
        let _ = mode;
        child.wait().await
    })
    .await;
    match reaped {
        Ok(Ok(_)) => ReapOutcome::Reaped,
        Ok(Err(_)) | Err(_) => {
            tokio::spawn(async move {
                #[cfg(unix)]
                kill_process_group(process_group);
                let _ = child.start_kill();
                let _ = child.wait().await;
            });
            ReapOutcome::Detached
        }
    }
}

#[cfg(unix)]
pub(super) fn kill_process_group(process_group: Option<u32>) {
    let Some(process_group) = process_group.filter(|id| *id != 0 && *id != std::process::id())
    else {
        return;
    };
    // SAFETY: the child was launched with process_group(0), so -pid denotes only its new group.
    unsafe { libc::kill(-(process_group as libc::pid_t), libc::SIGKILL) };
}

#[cfg(unix)]
pub(super) struct ProcessGroup(pub(super) Option<u32>);

#[cfg(unix)]
impl ProcessGroup {
    pub(super) fn disarm(&mut self) {
        self.0 = None;
    }
}

#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        kill_process_group(self.0);
    }
}
