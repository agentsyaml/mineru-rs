use std::sync::{Arc, Mutex};
use tokio::{
    sync::{Mutex as AsyncMutex, oneshot},
    task::JoinHandle,
};

#[derive(Clone)]
pub struct RasterWorkers {
    state: Arc<Mutex<RasterWorkerState>>,
    drain_gate: Arc<AsyncMutex<()>>,
}

impl Default for RasterWorkers {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            drain_gate: Arc::default(),
        }
    }
}

#[derive(Default)]
struct RasterWorkerState {
    draining: bool,
    owners: Vec<JoinHandle<()>>,
}

impl RasterWorkers {
    async fn reap(&self) {
        let owners = {
            let mut state = self.state.lock().expect("raster worker registry poisoned");
            let mut owners = Vec::new();
            let mut i = 0;
            while i < state.owners.len() {
                if state.owners[i].is_finished() {
                    owners.push(state.owners.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            owners
        };
        for owner in owners {
            let _ = owner.await;
        }
    }

    pub(super) async fn submit<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        self.reap().await;
        let (send, receive) = oneshot::channel();
        {
            let mut state = self.state.lock().expect("raster worker registry poisoned");
            if state.draining {
                return Err("image preparation workers are draining".into());
            }
            let owner = tokio::spawn(async move {
                let result = tokio::task::spawn_blocking(job)
                    .await
                    .map_err(|_| "image preparation worker stopped".to_string())
                    .and_then(|result| result);
                let _ = send.send(result);
            });
            state.owners.push(owner);
        }
        receive
            .await
            .map_err(|_| "image preparation worker stopped".to_string())?
    }

    #[cfg(test)]
    pub(crate) async fn test_admission(&self) -> Result<(), String> {
        self.submit(|| Ok(())).await
    }

    pub async fn drain(&self) {
        let _drain = self.drain_gate.lock().await;
        let owners = {
            let mut state = self.state.lock().expect("raster worker registry poisoned");
            state.draining = true;
            std::mem::take(&mut state.owners)
        };
        for owner in owners {
            let _ = owner.await;
        }
    }
}
