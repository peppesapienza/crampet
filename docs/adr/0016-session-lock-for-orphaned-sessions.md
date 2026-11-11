# 0016 — A lock the session's writer holds tells an orphaned session from a live one
Status: Accepted · Date: 2026-10-28

## Context
A session's `events.ndjson` ends with a terminal `stateChanged` (D42, D46). When the process that writes it dies
first (killed, crashed, `SIGKILL`ed by a shutdown) nothing writes one, and every reader of the log (the index's
`running` row, `sessions(of:)`, `RunProgress`) takes the session for live. The Mac app lists it `Running` for good and
cannot stop it: only the `Engine` that started a session can cancel it (#186). A reader has to tell "the writer is
still there" from "the writer is gone", and the log can't say, as the dead writer can't append.

What the answer has to survive:
- **A long quiet step.** A first build or a cold simulator boot logs nothing for minutes (`building`, `preparingDevice`).
- **A sleeping laptop.** A live session stops writing for hours and goes on when the lid opens.
- **Another process.** The CLI starts a session and the app lists it; the app starts one and a second app window or
  the CLI lists it. The reader is never the writer.
- **A reused pid.** A day-old session's pid may belong to another process now.
- **A reader with a read-only store**, and several readers at once.
- **Linux.** The domain contexts must build there (boundary 10); the mechanism is only needed where sessions run, but a
  platform-specific process table is more to keep right than a portable primitive.
- **Sessions already on disk**, written before the answer existed. Session `C76E907C-…` of the sample project is one.

## Decision
**The session's writer holds an exclusive `flock` on `<session>/session.lock` for as long as it can write the log; a
reader probes it.**
- `LiveSession` creates the file and takes `LOCK_EX | LOCK_NB` before it opens the log (`O_CLOEXEC`, so the child
  processes it starts, `xcodebuild`, `simctl` and `claude`, don't inherit the lock and outlive it), and lets go in
  `end()`, after the terminal event and the index are written. The kernel drops the lock when the process dies, however
  it dies.
- A reader opens the file read-only and tries `LOCK_SH | LOCK_NB`. Refused: someone holds it, the writer is alive.
  Granted: nobody does, and a granted lock never turns into a held one, as the writer takes it before the first line.
  A session ends by recording its terminal event first and letting go second, so a reader that finds the lock free looks
  at the log (or the index) once more before it says the session was lost.
- A session with a lock that nobody holds and a log without a terminal event is **`abandoned`**: a new `SessionState`
  (terminal) that `Engine.sessions(of:)` reports for it and `Engine.events` ends its stream with. Readers derive it
  every time; `RunProgress`, `RunOutcome` (`error`) and the app treat it like any other terminal state.
- A file system that can't lock (`flock` fails for a reason other than the lock being held) leaves the session
  unlocked rather than failing the run: readers find no usable lock and treat it as one without. A lock file this
  process can't open (no descriptors left, not its file) says nothing either way and reads as alive.
- A session **without a lock file** (written by an older Crampet, or a folder copied from CI) can't be asked. It is
  abandoned when its log hasn't been written to for **an hour**. That is the one place the clock is used: a stopgap for
  sessions that already exist, which a new one never needs, and a sleeping laptop's false positive heals itself, as
  the verdict is recomputed from the file's age on every read.
- **The engine never appends the terminal event, nor finishes the index's row.** The log has one writer (`EventLog`),
  and a reader that appends makes two: a wrong verdict would give a live session duplicate numbers (`STORAGE_FAILED`
  on its next append), and two readers would race. A listing would also write, which a read-only store or a CI runner
  can't. The log stays a record of what the session did, "it stopped here" is what a reader concludes from it, and the
  verdict is as current as the lock. The index row stays `running`; nothing in M1–M3 reads a row's status without the
  log. Closing it is a later, explicit command (see Consequences).
- No LLM or network on this path (boundary 4): it is a file open and a `flock`.

## Alternatives considered
- **A heartbeat, or the log's last-write time.** The writer appends a `heartbeat` event, or `utimes` the log, every
  N seconds, and a reader calls the session lost once it is older than 2–3 N. Cost: a wake-up and a write per session
  every N seconds, for a rare event, and a `heartbeat` line in every log (an event that means nothing to the history,
  numbered and replayed). It is wrong both ways: a laptop that sleeps looks lost on waking (the process wasn't), a
  build the writer's own task blocks on looks lost unless the heartbeat has its own task, and a crash reads as live
  for up to N×3 seconds. The threshold is a guess every time. Kept only as the stopgap for sessions without a lock.
- **Recording the owner's pid and start time (and the boot id) and checking the process table.** `owner.json` holds
  `{pid, start, boot}`; a reader asks `kill(pid, 0)` and the process's start time (`sysctl KERN_PROC_PID` on macOS,
  `/proc/<pid>/stat` on Linux), and a different boot id means the machine rebooted. No clock, no writes after the
  first, a sleeping laptop is right. But: two platform implementations of "when did this pid start" to keep correct
  (the units differ and Linux's is relative to a boot time that moves with clock steps), a zombie counts as alive
  unless the state is read too, a container's pid namespace can show another process under the pid, and the start
  time is compared by equality of an opaque token the reader can't check. A lock is what the process table
  approximates.
- **The `Engine` that started a session keeps an in-memory list, and the app asks it.** Fixes nothing for the CLI's
  sessions or a relaunched app: the point is a verdict about a writer that isn't this process.
- **Append the terminal event on discovery.** Rejected under the decision. If wanted, a command that reaps lost
  sessions explicitly (below) is the place, where an operator asks for the write.

## Consequences
- `Persistence` gets `SessionLock` (hold and probe); `SessionFolder.lock` names the file. `LiveSession` holds the lock.
  `Engine` decides (`SessionLiveness`, a pure function of the probe, the log's last write and the clock) and reports
  it. `SessionState.abandoned` is the only change to the domain-facing vocabulary; the logs' format and the index are
  unchanged. `SessionState` can decode `abandoned` from a log, but nothing writes it.
- `Engine.sessions(of:)` costs one `open` and `flock` per session the index says is running (a handful). `events` on a
  session of another process probes only when the log has nothing new, at its existing 500 ms poll.
- `flock` is an advisory lock on a local file system, which is what the store is: the index is SQLite in WAL mode,
  which already needs shared local memory (D37, D44). A store on a network share isn't supported, for that reason.
- A child that is `fork`ed (not `posix_spawn`ed) while the lock is held keeps a copy of the descriptor until it
  execs, so a reader can read `held` for that instant after the writer let go. That errs towards alive.
- A lock held by a hung but live writer reads as live, like any liveness check short of a heartbeat from its work.
- Follow-up, not decided here: a `crampet sessions reap` that, on request, appends the terminal event and finishes the
  index row of a lost session, and the index rebuild applying the same verdict. Android sessions (M7) and the
  authoring and heal sessions take the lock the same way when they get a log.

## Validation
`PersistenceTests`: a lock held by another file description reads held, a released or dropped one reads free, a missing
file reads unknown; `EngineTests`: a session whose log ends mid-run with a free lock is listed `abandoned`, one with a
held lock stays `executing`, one without a lock follows the one-hour rule (`SessionLiveness` on explicit times, and the log's age in the listing), and `events` ends a dead
session's stream with the `abandoned` entry; `CrampetWorkspaceTests` replay a recorded orphan (`Fixtures/sessions/orphaned-run`).
Run `crampet run`, `kill -9` it, and the app's session reads Abandoned within one refresh.
