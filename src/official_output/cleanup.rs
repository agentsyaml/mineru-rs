use super::paths::{open_child_nofollow, sibling_name};
use super::validate::io;
use crate::{OfficialOutputManifest, VlmResult};
use cap_std::fs::Dir;
use std::io as stdio;

pub(super) fn create_private_stage(directory: &Dir) -> VlmResult<(std::ffi::OsString, Dir, Dir)> {
    let parent_name = sibling_name("staging-parent");
    directory.create_dir(&parent_name).map_err(io)?;
    let parent = match directory
        .try_clone()
        .map_err(io)
        .and_then(|directory| open_child_nofollow(directory, &parent_name))
    {
        Ok(parent) => parent,
        Err(error) => {
            let _ = directory.remove_dir(&parent_name);
            return Err(error);
        }
    };
    if let Err(error) = parent.create_dir("stage").map_err(io) {
        remove_private_stage(directory, &parent_name, parent);
        return Err(error);
    }
    let stage = match parent
        .try_clone()
        .map_err(io)
        .and_then(|parent| open_child_nofollow(parent, "stage"))
    {
        Ok(stage) => stage,
        Err(error) => {
            remove_private_stage(directory, &parent_name, parent);
            return Err(error);
        }
    };
    Ok((parent_name, parent, stage))
}

pub(super) fn remove_private_stage(directory: &Dir, parent_name: &std::ffi::OsStr, parent: Dir) {
    let _ = remove_private_stage_outcome(directory, parent_name, parent);
}

fn remove_private_stage_outcome(
    directory: &Dir,
    parent_name: &std::ffi::OsStr,
    parent: Dir,
) -> CleanupOutcome {
    // The parent handle reaches only our private staging tree. The outer removal is
    // descriptor-relative and deliberately non-recursive.
    let mut outcome = CleanupOutcome::default();
    if let Err(error) = parent.remove_dir_all("stage")
        && error.kind() != stdio::ErrorKind::NotFound
    {
        outcome.failed = true;
    }
    drop(parent);
    if directory.remove_dir(parent_name).is_err() {
        outcome.failed = true;
    }
    outcome
}
pub(crate) struct OfficialCommit {
    pub(crate) manifest: OfficialOutputManifest,
    pub(crate) cleanup: CleanupOutcome,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct CleanupOutcome {
    failed: bool,
}

impl CleanupOutcome {
    pub(crate) fn failed(self) -> bool {
        self.failed
    }

    fn merge(&mut self, other: Self) {
        self.failed |= other.failed;
    }
}

pub(super) struct CleanupAdmission {
    pub(super) sender: std::sync::mpsc::SyncSender<CleanupJob>,
    pub(super) done: std::sync::mpsc::Receiver<CleanupOutcome>,
    pub(super) job: CleanupJob,
}

pub(super) struct CleanupJob {
    pub(super) directory: Dir,
    pub(super) backup: Option<Backup>,
    pub(super) staging_parent_name: std::ffi::OsString,
    pub(super) staging_parent: Dir,
}

impl CleanupAdmission {
    pub(super) fn new(
        directory: &Dir,
        staging_parent_name: std::ffi::OsString,
        staging_parent: &Dir,
    ) -> VlmResult<Self> {
        // Retain every capability before admitting the worker. If admission fails, begin owns
        // the original capabilities and removes the staging tree synchronously.
        let directory = directory.try_clone().map_err(io)?;
        let staging_parent = staging_parent.try_clone().map_err(io)?;
        let (sender, receiver) = std::sync::mpsc::sync_channel::<CleanupJob>(1);
        let (done_sender, done) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("official-output-cleanup".into())
            .spawn(move || {
                if let Ok(cleanup) = receiver.recv() {
                    let _ = done_sender.send(cleanup.run());
                }
            })
            .map_err(io)?;
        Ok(Self {
            sender,
            done,
            job: CleanupJob {
                directory,
                backup: None,
                staging_parent_name,
                staging_parent,
            },
        })
    }

    pub(super) fn detach(self, wait: bool) -> CleanupOutcome {
        // The worker was admitted before publication and is blocked in recv, so this cannot
        // silently lose the cleanup capability. If it died, retain no leak by cleaning with the
        // same no-follow capabilities in this caller.
        if let Err(error) = self.sender.send(self.job) {
            error.0.run()
        } else if wait {
            self.done.recv().unwrap_or(CleanupOutcome { failed: true })
        } else {
            CleanupOutcome::default()
        }
    }
}

impl CleanupJob {
    fn run(self) -> CleanupOutcome {
        let Self {
            directory,
            backup,
            staging_parent_name,
            staging_parent,
        } = self;
        let mut outcome = CleanupOutcome::default();
        if let Some(backup) = backup {
            outcome.merge(remove_backup(backup));
        }
        outcome.merge(remove_private_stage_outcome(
            &directory,
            &staging_parent_name,
            staging_parent,
        ));
        outcome
    }
}

pub(super) struct Backup {
    pub(super) name: std::ffi::OsString,
    pub(super) parent: Dir,
    pub(super) directory: Dir,
}

fn remove_backup(backup: Backup) -> CleanupOutcome {
    // The backup was opened no-follow before publication and lives under our private staging
    // parent. Never recurse through its former public pathname.
    let Backup {
        name,
        parent,
        directory,
    } = backup;
    let mut outcome = CleanupOutcome::default();
    match directory.read_dir(".") {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => {
                        let name = entry.file_name();
                        if directory.remove_dir_all(&name).is_err()
                            && directory.remove_file(&name).is_err()
                        {
                            outcome.failed = true;
                        }
                    }
                    Err(_) => {
                        outcome.failed = true;
                    }
                }
            }
        }
        Err(_) => outcome.failed = true,
    }
    // `name` is private to the staging parent, whose retained capability removes only this
    // original entry after its opened directory has been emptied.
    drop(directory);
    if parent.remove_dir(&name).is_err() {
        outcome.failed = true;
    }
    outcome
}
