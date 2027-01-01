//! How an intent waits without holding its model: what Swift's `@MainActor` methods do across an
//! `await`, where the model stays readable and other intents run.
//!
//! An intent runs its synchronous part and returns a [`Step`]: nothing more, or a job that owns
//! what it needs (`'static + Send`, so it runs on any executor) and answers with what to apply to
//! the model, which may wait again. A view runs the job away from the model and applies its answer
//! where the model lives (crampet-features: tokio, then the GPUI entity); [`Step::run`] does both
//! in place, for tests and callers that hold the model.

use std::fmt;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;

/// A job an intent waits on; its answer is applied to the model.
pub type Job<M> = Pin<Box<dyn Future<Output = Apply<M>> + Send>>;

/// A job's answer: a change to the model, and what to wait on next.
pub type Apply<M> = Box<dyn FnOnce(&mut M) -> Step<M> + Send>;

/// What an intent waits on next.
#[must_use = "a step does nothing until it is run"]
pub enum Step<M> {
    Done,
    Wait(Job<M>),
    /// Jobs that run at once and apply in the order they finish, as `async let` does.
    All(Vec<Step<M>>),
}

impl<M> fmt::Debug for Step<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Done => f.write_str("Done"),
            Self::Wait(_) => f.write_str("Wait(..)"),
            Self::All(steps) => f.debug_tuple("All").field(steps).finish(),
        }
    }
}

impl<M: 'static> Step<M> {
    /// Waits on `job`, then applies its output with `apply`.
    pub fn wait<T: Send + 'static>(
        job: impl Future<Output = T> + Send + 'static,
        apply: impl FnOnce(&mut M, T) -> Step<M> + Send + 'static,
    ) -> Self {
        Self::Wait(Box::pin(async move {
            let output = job.await;
            Box::new(move |model: &mut M| apply(model, output)) as Apply<M>
        }))
    }

    /// Waits on `job`, then applies its output, and is done.
    pub fn then<T: Send + 'static>(
        job: impl Future<Output = T> + Send + 'static,
        apply: impl FnOnce(&mut M, T) + Send + 'static,
    ) -> Self {
        Self::wait(job, move |model, output| {
            apply(model, output);
            Step::Done
        })
    }

    pub fn is_done(&self) -> bool {
        match self {
            Self::Done => true,
            Self::Wait(_) => false,
            Self::All(steps) => steps.iter().all(Self::is_done),
        }
    }

    /// The step of a model `M` that lives in a `W`: its answers apply to the `M` that `lens`
    /// finds when they arrive, and are dropped when it finds none.
    pub fn lens<W: 'static>(self, lens: fn(&mut W) -> Option<&mut M>) -> Step<W> {
        match self {
            Self::Done => Step::Done,
            Self::All(steps) => Step::All(steps.into_iter().map(|s| s.lens(lens)).collect()),
            Self::Wait(job) => Step::Wait(Box::pin(async move {
                let apply = job.await;
                Box::new(move |outer: &mut W| match lens(outer) {
                    Some(model) => apply(model).lens(lens),
                    None => Step::Done,
                }) as Apply<W>
            })),
        }
    }

    /// Then `next`, once this is done; `next` is made from the model then.
    pub fn and_then(self, next: impl FnOnce(&mut M) -> Step<M> + Send + 'static) -> Self {
        match self {
            Self::Done => Self::Wait(Box::pin(async move { Box::new(next) as Apply<M> })),
            Self::Wait(job) => Self::Wait(Box::pin(async move {
                let apply = job.await;
                Box::new(move |model: &mut M| apply(model).and_then(next)) as Apply<M>
            })),
            // The rest of a group is made once its last job applies.
            Self::All(steps) => Self::All(steps).joined().and_then(next),
        }
    }

    /// One job that runs a group's jobs at once and answers once they've all applied. Only for
    /// `and_then`, which needs to know when the group is over.
    fn joined(self) -> Self {
        let Self::All(steps) = self else {
            return self;
        };
        let mut jobs = Vec::new();
        for step in steps {
            push(step, &mut jobs);
        }
        joined(jobs)
    }

    /// Runs every job here and applies each answer to `model`, until there's nothing to wait on.
    pub async fn run(self, model: &mut M) {
        let mut jobs = Vec::new();
        push(self, &mut jobs);
        while !jobs.is_empty() {
            let (index, apply) = next_answer(&mut jobs).await;
            drop(jobs.swap_remove(index));
            push(apply(model), &mut jobs);
        }
    }
}

fn push<M>(step: Step<M>, jobs: &mut Vec<Job<M>>) {
    match step {
        Step::Done => {}
        Step::Wait(job) => jobs.push(job),
        Step::All(steps) => {
            for step in steps {
                push(step, jobs);
            }
        }
    }
}

async fn next_answer<M>(jobs: &mut [Job<M>]) -> (usize, Apply<M>) {
    poll_fn(|cx| {
        for (index, job) in jobs.iter_mut().enumerate() {
            if let Poll::Ready(apply) = job.as_mut().poll(cx) {
                return Poll::Ready((index, apply));
            }
        }
        Poll::Pending
    })
    .await
}

/// The first of `jobs` to answer applies, and the rest wait on, until none is left.
fn joined<M: 'static>(mut jobs: Vec<Job<M>>) -> Step<M> {
    if jobs.is_empty() {
        return Step::Done;
    }
    Step::Wait(Box::pin(async move {
        let (index, apply) = next_answer(&mut jobs).await;
        drop(jobs.swap_remove(index));
        Box::new(move |model: &mut M| {
            push(apply(model), &mut jobs);
            joined(jobs)
        }) as Apply<M>
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn applies_in_order_and_waits_again() {
        // Given a step whose answer starts another
        let step: Step<Vec<u32>> = Step::wait(async { 1 }, |model: &mut Vec<u32>, one| {
            model.push(one);
            Step::then(async { 2 }, |model: &mut Vec<u32>, two| model.push(two))
        });
        let mut model = Vec::new();

        // When it runs
        step.run(&mut model).await;

        // Then both apply in order
        assert_eq!(model, [1, 2]);
    }

    #[tokio::test]
    async fn a_group_runs_at_once_and_then_follows_it() {
        // Given a group whose first waits for its second, then a follow-up
        let (tx, rx) = tokio::sync::oneshot::channel::<u32>();
        // The first waits for the second, so they can only finish if both run at once.
        let first = Step::then(async move { rx.await.unwrap() }, |m: &mut Vec<u32>, n| {
            m.push(n);
        });
        let second = Step::then(
            async move {
                tx.send(1).unwrap();
                2
            },
            |m: &mut Vec<u32>, n| m.push(n),
        );
        let step = Step::All(vec![first, second]).and_then(|m| {
            m.push(3);
            Step::Done
        });

        // When it runs
        let mut model = Vec::new();
        step.run(&mut model).await;

        // Then they ran together, then the follow-up
        assert_eq!(model, [2, 1, 3]);
    }

    #[tokio::test]
    async fn a_lens_drops_answers_for_a_model_that_left() {
        // Given a step lensed into a model that may be gone
        let step: Step<u32> = Step::then(async { 5 }, |m: &mut u32, n| *m += n);

        // When it runs with the model there
        let mut outer: Option<u32> = Some(1);
        step.lens(Option::as_mut).run(&mut outer).await;

        // Then the answer applies
        assert_eq!(outer, Some(6));
        let step: Step<u32> = Step::then(async { 5 }, |m: &mut u32, n| *m += n);

        // When it runs with the model gone
        let mut gone: Option<u32> = None;
        step.lens(Option::as_mut).run(&mut gone).await;

        // Then the answer is dropped
        assert_eq!(gone, None);
    }
}
