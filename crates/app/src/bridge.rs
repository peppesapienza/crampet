//! The executor bridge (docs/spikes/11-tokio-gpui-bridge.md). GPUI polls the ports' futures on
//! its own executor and Engine needs tokio, so each call runs as a tokio task whose
//! `JoinHandle`, and each stream's channel, GPUI can await: neither needs a runtime around it.

use std::future::Future;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use tokio::runtime::Handle;
use tokio::task::{JoinError, JoinHandle};

/// Runs work on the app's tokio runtime for a caller on any executor.
#[derive(Debug, Clone)]
pub struct Bridge {
    runtime: Handle,
}

impl Bridge {
    pub fn new(runtime: Handle) -> Self {
        Self { runtime }
    }

    /// For work nobody wants once its caller is gone: dropping the future, as closing a view
    /// drops its GPUI task, stops it.
    pub async fn cancellable<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, JoinError> {
        // A dropped `JoinHandle` only detaches its task.
        let mut task = AbortOnDrop(self.runtime.spawn(work));
        (&mut task.0).await
    }

    /// For work that changes something: it finishes even if the view that asked has closed, so
    /// nothing is left half done.
    pub async fn detached<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, JoinError> {
        self.runtime.spawn(work).await
    }

    /// For work that changes something and whose end nobody waits for.
    pub fn in_background(&self, work: impl Future<Output = ()> + Send + 'static) {
        self.runtime.spawn(work);
    }

    /// For Engine's calls that block on a file or the Keychain, which must stay off the UI
    /// thread. They finish whether or not they're awaited.
    pub async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, JoinError> {
        self.runtime.spawn_blocking(work).await
    }

    /// Runs `produce`, which feeds a stream, until it's done or `reader_gone` says nobody reads
    /// the stream. The stream ends when its senders are dropped.
    pub fn while_read(
        &self,
        reader_gone: impl Future<Output = ()> + Send + 'static,
        produce: impl Future<Output = ()> + Send + 'static,
    ) {
        self.runtime.spawn(async move {
            tokio::select! {
                // Also while `produce` waits on a quiet source, where a refused send would
                // never tell it.
                () = reader_gone => {}
                () = produce => {}
            }
        });
    }
}

/// A call's result as a port returns it: a task that panicked, or was stopped by the runtime
/// shutting down, is the call failing.
pub fn flatten<T>(joined: Result<Result<T, CrampetError>, JoinError>) -> Result<T, CrampetError> {
    joined.unwrap_or_else(|error| {
        Err(CrampetError::new(
            Code::Internal,
            format!("The task didn't finish: {error}"),
        ))
    })
}

/// The answer of a call that can't fail. A panic carries on in the caller; a task the runtime
/// stopped has no answer, and only a quitting app stops it, so the caller waits to be dropped.
pub(crate) async fn answer<T>(joined: Result<T, JoinError>) -> T {
    match joined {
        Ok(value) => value,
        Err(error) => match error.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(_) => std::future::pending().await,
        },
    }
}

struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
