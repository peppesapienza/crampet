//! Where the models' jobs run: tokio, held as a GPUI global (docs/spikes/11-tokio-gpui-bridge.md).
//! A view drives an intent's [`Step`] with [`drive`]: each job runs on tokio, and its answer is
//! applied to the view on GPUI's thread, which then draws again. Dropping the returned task stops
//! the jobs.
//!
//! `gpui_tokio`'s pattern (spawn, abort on drop), not the crate: it would pull Zed's `util`.

use gpui::{App, Context, Global, Task};
use tokio::runtime::{Handle, Runtime as TokioRuntime};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crampet_workspace::step::{Apply, Step};

/// The runtime the views' jobs run on.
pub struct Runtime {
    /// `None` when the runtime is someone else's (`Runtime::with_handle`).
    owned: Option<TokioRuntime>,
    handle: Handle,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime").finish_non_exhaustive()
    }
}

impl Global for Runtime {}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(runtime) = self.owned.take() {
            runtime.shutdown_background();
        }
    }
}

impl Runtime {
    /// A runtime of two workers for every window: the jobs are I/O and timers, the heavy work is
    /// Engine's child processes.
    ///
    /// # Panics
    /// When the OS refuses the runtime's threads.
    pub fn init(cx: &mut App) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("crampet-views")
            .enable_all()
            .build()
            .expect("the views' tokio runtime");
        let handle = runtime.handle().clone();
        cx.set_global(Self {
            owned: Some(runtime),
            handle,
        });
    }

    /// Runs the views' jobs on a runtime the caller owns, such as the app's Engine's.
    pub fn with_handle(handle: Handle, cx: &mut App) {
        cx.set_global(Self {
            owned: None,
            handle,
        });
    }

    pub fn handle(cx: &App) -> Handle {
        cx.global::<Self>().handle.clone()
    }
}

/// Aborts the jobs a [`drive`] started when its task is dropped.
struct Jobs(Vec<AbortHandle>);

impl Drop for Jobs {
    fn drop(&mut self) {
        for job in &self.0 {
            job.abort();
        }
    }
}

/// Runs `step`'s jobs on tokio and applies each answer to the view, in the order they finish,
/// until there's nothing left to wait on. Dropping the task stops what's still running; so does
/// the view going away.
pub fn drive<V: 'static>(step: Step<V>, cx: &mut Context<V>) -> Task<()> {
    if step.is_done() {
        return Task::ready(());
    }
    let handle = Runtime::handle(cx);
    let (answers, mut received) = mpsc::unbounded_channel::<Apply<V>>();
    let mut jobs = Jobs(Vec::new());
    let mut pending = start(step, &handle, &answers, &mut jobs);
    cx.spawn(async move |view, cx| {
        while pending > 0 {
            let Some(apply) = received.recv().await else {
                return;
            };
            pending -= 1;
            let Ok(next) = view.update(cx, |view, cx| {
                // What the answer starts may make a timer, which needs the runtime.
                let _runtime = handle.enter();
                let next = apply(view);
                cx.notify();
                next
            }) else {
                return;
            };
            pending += start(next, &handle, &answers, &mut jobs);
        }
        drop(jobs);
    })
}

/// Starts every job of `step` on tokio, each sending its answer to `answers`; returns how many.
fn start<V: 'static>(
    step: Step<V>,
    handle: &Handle,
    answers: &mpsc::UnboundedSender<Apply<V>>,
    jobs: &mut Jobs,
) -> usize {
    match step {
        Step::Done => 0,
        Step::Wait(job) => {
            let answers = answers.clone();
            let running = handle.spawn(async move {
                let _ = answers.send(job.await);
            });
            jobs.0.retain(|job| !job.is_finished());
            jobs.0.push(running.abort_handle());
            1
        }
        Step::All(steps) => steps
            .into_iter()
            .map(|step| start(step, handle, answers, jobs))
            .sum(),
    }
}

/// Runs `step` to the end on the views' runtime, applying it to `model` in place: what the
/// gallery does to show a model as it is once loaded.
pub fn block_on<M: 'static>(step: Step<M>, model: &mut M, cx: &App) {
    block_until(step, model, cx, |_| false);
}

/// [`block_on`] until `done` says the model has what it waits for; the jobs still running then
/// are stopped. For a stream that goes on, like a device's frames.
pub fn block_until<M: 'static>(
    step: Step<M>,
    model: &mut M,
    cx: &App,
    mut done: impl FnMut(&mut M) -> bool,
) {
    let handle = Runtime::handle(cx);
    let mut jobs = tokio::task::JoinSet::new();
    spawn_into(step, &mut jobs, &handle);
    while !jobs.is_empty() {
        let Some(Ok(apply)) = handle.block_on(jobs.join_next()) else {
            continue;
        };
        let next = {
            let _runtime = handle.enter();
            apply(model)
        };
        if done(model) {
            return;
        }
        spawn_into(next, &mut jobs, &handle);
    }
}

fn spawn_into<M: 'static>(
    step: Step<M>,
    jobs: &mut tokio::task::JoinSet<Apply<M>>,
    handle: &Handle,
) {
    match step {
        Step::Done => {}
        Step::Wait(job) => {
            jobs.spawn_on(job, handle);
        }
        Step::All(steps) => {
            for step in steps {
                spawn_into(step, jobs, handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{AppContext, TestAppContext};

    use super::*;

    #[derive(Default)]
    struct Counter {
        applied: Vec<u32>,
    }

    #[gpui::test]
    async fn answers_apply_to_the_view_in_the_order_they_finish(cx: &mut TestAppContext) {
        // Given a view with a slow step and a quick one that chains
        cx.update(Runtime::init);
        let counter = cx.new(|_| Counter::default());

        // When both are driven
        let task = counter.update(cx, |_, cx| {
            let slow = Step::then(
                async { tokio::time::sleep(Duration::from_millis(60)).await },
                |c: &mut Counter, ()| c.applied.push(1),
            );
            let quick = Step::wait(
                async { tokio::time::sleep(Duration::from_millis(10)).await },
                |c: &mut Counter, ()| {
                    c.applied.push(2);
                    Step::then(async {}, |c: &mut Counter, ()| c.applied.push(3))
                },
            );
            drive(Step::All(vec![slow, quick]), cx)
        });
        cx.executor().allow_parking();
        task.await;

        // Then answers apply as they finish
        counter.read_with(cx, |c, _| assert_eq!(c.applied, [2, 3, 1]));
    }

    #[gpui::test]
    async fn dropping_the_task_stops_its_jobs(cx: &mut TestAppContext) {
        // Given a view driving a pending job
        cx.update(Runtime::init);
        let counter = cx.new(|_| Counter::default());
        let (sent, mut finished) = mpsc::unbounded_channel::<()>();
        let task = counter.update(cx, |_, cx| {
            let job = async move {
                tokio::time::sleep(Duration::from_millis(50)).await;
                let _ = sent.send(());
            };
            drive(Step::then(job, |c: &mut Counter, ()| c.applied.push(1)), cx)
        });

        // When the task is dropped
        drop(task);
        cx.executor().allow_parking();

        // Then the job is aborted and nothing applies
        // The aborted job drops its sender without sending.
        assert_eq!(finished.recv().await, None);
        counter.read_with(cx, |c, _| assert_eq!(c.applied, [] as [u32; 0]));
    }
}
