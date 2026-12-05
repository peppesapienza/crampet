# Spike #268 — Engine's tokio streams into GPUI

Date: 2026-12-05 · macOS 27 (Apple silicon) · Rust 1.100.1 · GPUI from Zed at `1a851b9f` (see
[10-gpui](10-gpui.md) for the source and how it builds).
Reproduce: `cd spikes/rust/gpui && cargo run --release --bin bridge`. It runs six scenarios, one window each, prints
the table below and quits.

**Read with care.** The Mac was shared with other agents' builds (load average 70–100 during the run) and its
screen was locked, so GPUI drew no frames ([07](10-gpui.md)): every column but "event → paint" is measured;
that one is still owed.

## Question
`Engine` will run on tokio; GPUI has its own foreground and background executors. Can the app own a tokio runtime,
stream a session's events into a GPUI entity with low latency, and cancel both ways without leaking?

## What was built
- **The runtime**: a 2-worker multi-thread tokio runtime built in `main`, stored as a GPUI `Global`, and shut
  down with `shutdown_timeout(1 s)` when the app quits.
- **The session**: an `Engine` stand-in on tokio that paces the lines of `packages/ui/Fixtures/sessions/*/
  events.ndjson` into a bounded `tokio::sync::mpsc` channel (1,024), each stamped with when it was sent. It ends, fails
  with an error, panics, or runs until stopped.
- **The view**: an entity whose `cx.spawn` task reads the channel. After each `recv().await` it drains what's
  already queued (`try_recv`, up to 4,096) and applies the batch in one `update` and one `notify`. When the channel
  closes it awaits the session's `JoinHandle` and shows `Ended` or `Failed(…)`.
- **Cancellation from the UI**: the view owns the `cx.spawn` task, which owns the receiver and an abort guard
  for the tokio task. Closing the window releases the entity, which drops the task, which drops both. The session
  sees `tx.closed()` (in a `select!` with its timer) or a failed `send`, and stops; the abort guard catches a
  session that's waiting on something else, since dropping a tokio `JoinHandle` only detaches it.
- tokio's channels and `JoinHandle` are runtime-agnostic futures, so GPUI's executor can await them directly; only
  `spawn` and timers need the runtime.

## Results

| Scenario | Events/s | Events | Entity updates | Handoff p50 / p99 (ms) | Outcome | Cancellation | tokio tasks alive after |
|---|---|---|---|---|---|---|---|
| realistic, ends | 100 | 1,000 | 995 | 0.034 / 3.6 | `Ended` | view updated 0.05 ms after the task ended | 0 |
| high, ends | 9,630 | 50,000 | 3,130 | 0.023 / 2.5 | `Ended` | view updated 0.02 ms after | 0 |
| session fails | 101 | 200 | 200 | 0.041 / 1.8 | `Failed("the driver went away")` | view updated 0.02 ms after | 0 |
| session panics | 99 | 200 | 200 | 0.024 / 2.9 | `Failed("the session panicked")` | view updated 0.03 ms after | 0 |
| window closed, realistic | 100 | 317 | 317 | 0.024 / 1.5 | — | **tokio task gone 9.9 ms after the close** | 0 |
| window closed, high | 10,030 | 32,040 | 2,142 | 0.008 / 0.2 | — | **tokio task gone 7.5 ms after the close** | 0 |

- **Handoff** is from the `send` on tokio to the entity's `update` on GPUI's main thread. The p50 is tens of
  microseconds; the p99 ranged from 0.6 to 4.8 ms across three runs and tracks the
  machine's load; it's well under a frame.
- **At 10,000 events a second** the main thread kept up: batching made ~3 events per entity update, ~3,000
  updates a second, and no event was lost (50,000 of 50,000). The channel's bound is the backpressure if it ever
  falls behind.
- **Both directions cancel**, and `num_alive_tasks()` on the runtime is 0 after every scenario. A failure and a panic
  both reach the view through the `JoinHandle`, within 0.1 ms of the task's end.
- Closing a window takes ~8–10 ms to reach tokio: GPUI releases the entity on its next effect flush, not inside
  `remove_window`.

## Zed already does this
Zed has a `gpui_tokio` crate (`init` builds a 2-worker runtime as a `Global`; `init_from_handle` takes ours;
`Tokio::spawn` runs a future on tokio and returns a GPUI `Task` that aborts the tokio task when dropped). It's the
same pattern as the spike's abort guard. The app can use it with its own runtime (`init_from_handle`), or copy its 100
lines. It comes from the same pinned revision.

## Conclusion
**Go.** The pattern for the app (13 §6 "Two executors"):
1. The app builds its tokio runtime and hands it to GPUI as a global (or `gpui_tokio::init_from_handle`). `Engine`
   is created on it.
2. `Engine` streams are tokio `mpsc` receivers (or anything that's a `Stream`); a view reads one from `cx.spawn`,
   drains what's queued, and updates once per batch.
3. The view owns the reading task and an abort guard for the tokio side. Closing the view stops the session's
   stream; the session ending or failing reaches the view through the closed channel and the `JoinHandle`.

## Left
- **Event → paint latency**, which needs drawn frames: from `spikes/rust/gpui`, `cargo run --release --bin bridge`
  on an unlocked Mac, on a Linux desktop session (Wayland and X11) and on Windows 11; the column is blank here.
- Adding the pattern to [13 §6](../13-rust-rebuild.md#6-the-gpui-app) (outside this spike's files).
