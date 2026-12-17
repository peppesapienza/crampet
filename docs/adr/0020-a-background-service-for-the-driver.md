# 0020 — A background service that keeps the driver between `crampet` commands
Status: Proposed · Date: 2026-12-17

## Context
[ADR-0019](0019-keep-the-driver-between-runs.md) keeps a driver running inside the process that started it: the app and
`crampet run --watch`. Separate commands, which a script or a coding agent issues, still start and stop their own:

| One-step flow, median of 10 ([benchmark](../benchmarks/2026-12-16b/README.md)) | |
|---|---|
| `crampet run` | 11.2 s |
| A rerun in `crampet run --watch` | 6.6 s |
| agent-device, whose daemon stays up | 6.4 s |

Only a process that outlives the command can close that gap. ADR-0019 put it off for what it adds: an API and a token,
secrets sent across, versions to match, its own shutdown and crashes. This is a design that keeps each of those small.

Three facts shape it:
- **The driver's output must be read by a live Crampet process**, which hides the secrets XCTest logs (D43).
- **The driver already serves HTTP on loopback with a token**, so any process of the user's can drive it directly.
- **`LaunchedDriver` is already the seam.** It says whether the driver exited or answers, moves its log, and stops it. A
  driver in another process can be one more implementation, and the run doesn't change.

## Decision
**The service owns drivers, never runs.** It starts a driver, keeps it, redacts its output, holds the simulator's lock
and stops it. The command still reads the flows and secrets, builds and installs the app, drives, writes the session and
the index, and decides the exit code.

So environment variables, the current folder, Ctrl-C, `--artifacts-dir` and CI output work as they do now, and a bug in
the service can cost a run its driver but not its results.

### A command's lease
1. The command picks its simulator and asks the service for it, over one connection that stays open: the **lease**.
2. The service takes the simulator's lock (ADR-0019), or says who has it. The command boots the simulator.
3. The command builds the driver if needed, then sends what `DriverLauncher::start` takes: the products, the simulator,
   the locale, the log's path and the secrets to hide. If the kept driver fits by ADR-0019's rules it's used again.
   Otherwise the service stops it and starts another. The answer is the driver's port and token.
4. The command drives it directly. The service isn't in the path of any step, so steps cost what they cost now.
5. At the end the command says how it went. `completed` keeps the driver; anything else stops it. **A lease whose
   connection closes without a word is a command that died**: its driver is stopped.

`KeptDrivers` moves into the service as it is: 10 idle minutes, 50 uses, the request file for the app and other holders.

### Its life
- **The first command that wants it starts it**: `crampet service`, a process of its own, from the same executable. No
  launchd job, no login item, nothing to install.
- **It ends by itself** once it has no driver and no lease, so at most 10 minutes after the last command.
- `crampet service stop` ends it now, and `crampet doctor` shows whether it's running and what it holds.
- **If it can't be reached or started, the command starts its own driver**, as today, and logs why. The service makes a run
  faster; no run needs it.
- **If it's killed**, the lock is freed and the next command stops the leftover driver (#371). A run in progress fails as
  it does when its driver dies.
- **Another version's service is replaced, not talked to.** The first message carries the version and the executable's
  build. An idle one retires and the command starts its own version's. A busy one finishes its leases; meanwhile the
  command starts its own driver.

### Talking to it
Loopback HTTP on the `http` crate, as the MCP endpoint does, so it's the same on the three OSes. The port and a random
token are in a file in the store that only the user can read (`0600`; the user's ACL on Windows). A request without
the token is refused, and so is one with an `Origin` header, which is what a web page would send. One service per store.

### Secrets
The command sends the values its run can type, because the driver's log has to hide them and those of the runs before
(ADR-0019). They stay in the service's memory until that driver stops. They're never written, logged or given back, and
the type that holds them has no `Debug` that shows them (`Secret<T>`). This widens where a secret lives: from one
command's memory to up to 10 minutes in another process of the same user.

### Who uses it
- `crampet run`, and `crampet device`, whose first screen takes 9.4 s against agent-device's 4.2 s.
- **Not** `--ci`, which wants a clean start and no process left behind.
- **Not** `--watch` or the app at first. They already keep their own, and a command that needs the simulator asks them for
  it. Moving the app over would let app and commands share a driver, but it then needs to find `crampet`.
- Authoring later, if its start turns out to matter next to the agents' time.

### On or off
**Off at first, behind a setting that commands read** (`crampet service on` / `off`, in `settings.json`), then on by
default once the validation below holds: the path the app's setting took. When it leaves a simulator ready, the command says
so in one line, with how to stop it.

## Alternatives considered
- **The service runs the flows, and the command only shows them**, as agent-device's daemon does. It would save the
  command's own start as well, at most the ~0.2 s a refused run takes end to end. But the caller's environment, folder and
  cancellation would all have to cross, every `RunRequest` change would change the protocol, and an old service would run
  new flows with old code.
- **A launchd agent.** It restarts by itself and starts at login, and needs installing, removing and an equivalent on each
  OS. A process that starts on demand and ends when idle needs none of it.
- **A Unix socket** instead of HTTP. File permissions would replace the token, but Windows needs named pipes beside it, and
  the `http` crate is there.
- **Leaving `xcodebuild` running with its port in a file**: nobody is left to hide secrets in its log (ADR-0019).
- **No service.** People who rerun have the app and `--watch`. A coding agent can't use either well: it issues one
  command at a time. This is the choice if that use doesn't matter.

## Consequences
- A second `crampet run` should take about **7 s** instead of 11.2 s: `--watch`'s 6.6 s plus the command's start.
  It's an estimate, and the first thing to measure. That's close to agent-device's 6.4 s, not ahead of it; skipping the
  duplicate install (#360, ~0.4 s) would make them about equal.
- The first command after a quiet spell is as slow as today.
- A process the user didn't start, with a driver's few hundred MB while idle.
- One new adapter crate for both ends of the protocol, and a `crampet service` command (`contracts/baseline`). `/v1`, the
  event log and the flow format don't change.
- Two versions of Crampet used in turn replace each other's service, and lose its benefit.
- Android's driver (M10) gets this with its own `DriverLauncher`.

## Order of work
Each step is useful or removable on its own:
1. **Measure first, a day at most:** a throwaway service with one hard-coded driver, to check the 7 s. Over 8 s, stop here.
2. The protocol and both ends, tested on fakes: leases, a dead command, a dead service, another version.
3. `crampet run` through it, with `crampet service on | off | stop` and `doctor`'s line.
4. `crampet device` through it.

## Validation
- The second of two `crampet run` commands on the one-step flow takes under 7.5 s at the median, n=10, and the first is no
  slower than today.
- `crampet device`'s first screen takes under 5.5 s at the median with a driver ready, n=10.
- 50 separate `crampet run`s of the fixture's six flows pass, the last ten no slower than the first.
- `SIGKILL` of the command, then of the service, during a run: the next run passes, 10 of 10 each.
- Two runs with different secrets: neither is in any file under the store, or in the service's log.
- After an upgrade with an old service running, the next command passes, and the one after it is fast.
- It's on by default only after these hold.

## For the owner to decide
1. **Build it at all?** Recommended: yes, starting with the measurement. It's the only thing that speeds up separate
   commands, which is how a coding agent uses Crampet.
2. **Off at first?** Recommended: yes, then on by default once it's validated.
3. **Secrets in its memory for up to 10 minutes?** Recommended: accept. It's the same user's process, and without it the
   driver's log can't hide them.
