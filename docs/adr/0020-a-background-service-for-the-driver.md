# 0020 — A background service that keeps the driver between `crampet` commands
Status: Accepted · Date: 2026-12-27

## Context
[ADR-0019](0019-keep-the-driver-between-runs.md) keeps a driver running inside the process that started it: the app
and `crampet run --watch`. Separate commands, which a script or a coding agent issues, still start and stop their own:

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
- **`LaunchedDriver` is already the seam.** It says whether the driver exited or answers, moves its log, and stops it.
  A driver in another process can be one more implementation, and the run doesn't change.

## Decision
**The service owns drivers, never runs.** It starts a driver, keeps it, redacts its output, holds the simulator's lock
and stops it. The command still reads the flows and secrets, builds and installs the app, drives, writes the session
and the index, and decides the exit code.

So environment variables, the current folder, Ctrl-C, `--artifacts-dir` and CI output work as they do now, and a bug
in the service can cost a run its driver but not its results.

### A command's lease
1. The command picks its simulator and asks the service for it, over one connection that stays open: the **lease**.
2. The service takes the simulator's lock (ADR-0019), or says who has it. The command boots the simulator.
3. The command builds the driver if needed, then sends what `DriverLauncher::start` takes: the products, the
   simulator, the locale, the log's path and the secrets to hide. If the kept driver fits by ADR-0019's rules it's
   used again. Otherwise the service stops it and starts another. The answer is the driver's port and token.
4. The command drives it directly. The service isn't in the path of any step, so steps cost what they cost now.
5. At the end the command says how it went. `completed` keeps the driver; anything else stops it. **A lease whose
   connection closes without a word is a command that died**: its driver is stopped.

`KeptDrivers` moves into the service as it is: 10 idle minutes, 50 uses, the request file for the app and other
holders.

### Its life
- **The first command that wants it starts it**: `crampet background serve`, a process of its own, from the same
  executable. No launchd job, no login item, nothing to install.
- **It ends by itself** once it has no driver and no lease, so at most 10 minutes after the last command.
- `crampet background stop` ends it, once a run in progress is over, and `crampet background` shows whether it's
  running and what it holds.
- **If it can't be reached or started, the command starts its own driver**, as today, and logs why. The service makes
  a run faster; no run needs it.
- **If it's killed**, the lock is freed and the next command stops the leftover driver (#371). A run in progress fails
  as it does when its driver dies.
- **Another version's service is replaced, not talked to.** The first message carries the version and the executable's
  build. An idle one retires and the command starts its own version's. A busy one finishes its leases; meanwhile the
  command starts its own driver.

### Talking to it
Loopback TCP, one JSON message a line, the same on the three OSes. **The connection is the lease**, so the kernel says
when a command died. The port and a random token are in a file in the store that only the user can read (`0600`; the
user's ACL on Windows). The first line must carry the token, or the connection is closed; a web page's request isn't
JSON, so it gets nowhere. The service answers with a second value from that file before it's sent any secret: a killed
one leaves the file behind, and another user's process can have its port by then. One service per store.

### Secrets
The command sends the values its run can type, because the driver's log has to hide them (ADR-0019). **The service
lets go of them when the run ends**, whether or not it keeps the driver: between runs the driver's output is dropped,
so there is nothing to hide them from.

What a driver typed in one run can still show up in a line of the next one's log. So the service remembers a keyed
hash of each value, and hands the driver only to a run that hides all of them too, which every run of the same
environment does. Another run gets a new driver. The same rule replaces ADR-0019's for the app and `--watch`, which
kept the values.

They're never written, logged or given back. The service starts with a short list of the caller's environment
variables, so `SECRET_*` ones don't reach it.

### Who uses it
- `crampet run`, and `crampet device`, whose first screen takes 9.4 s against agent-device's 4.2 s.
- **Not** `--ci`, which wants a clean start and no process left behind.
- **Not** `--watch` or the app at first. They already keep their own, and a command that needs the simulator asks them
  for it. Moving the app over would let app and commands share a driver, but it then needs to find `crampet`.
- Authoring later, if its start turns out to matter next to the agents' time.

### On or off
**On by default** (owner, 2026-12-27: no rollout). The app's "Keep the simulator ready between runs" setting turns it
off too: both are the same wish. `crampet background off` sets it from the CLI. The command that starts the service
says so in one line, with how to stop it.

## Alternatives considered
- **The service runs the flows, and the command only shows them**, as agent-device's daemon does. It would save the
  command's own start as well, at most the ~0.2 s a refused run takes end to end. But the caller's environment, folder
  and cancellation would all have to cross, every `RunRequest` change would change the protocol, and an old service
  would run new flows with old code.
- **A launchd agent.** It restarts by itself and starts at login, and needs installing, removing and an equivalent on
  each OS. A process that starts on demand and ends when idle needs none of it.
- **HTTP** on the `http` crate, as the MCP endpoint has. A lease needs one connection held open both ways, which a
  request and its answer aren't.
- **A Unix socket.** File permissions would replace the token, but Windows needs named pipes beside it.
- **Keeping the secrets while the driver is kept**, as proposed first: up to 10 minutes in another process, to save a
  new driver when two runs' secrets differ. That's rare, and the start costs what it does today.
- **Leaving `xcodebuild` running with its port in a file**: nobody is left to hide secrets in its log (ADR-0019).
- **No service.** People who rerun have the app and `--watch`. A coding agent can't use either well: it issues one
  command at a time. This is the choice if that use doesn't matter.

## Consequences
- A second `crampet run` should take about **7 s** instead of 11.2 s: `--watch`'s 6.6 s plus the command's start. It's
  an estimate, and the first thing to measure. That's close to agent-device's 6.4 s, not ahead of it; skipping the
  duplicate install (#360, ~0.4 s) would make them about equal.
- The first command after a quiet spell is as slow as today.
- A process the user didn't start, with a driver's few hundred MB while idle.
- Both ends of the protocol are in `engine`, beside the `KeptDrivers` they share, and the CLI gets `crampet
  background` (`contracts/baseline`; `crampet service` would be one letter from `crampet services`). `/v1`, the event
  log and the flow format don't change.
- Two versions of Crampet used in turn replace each other's service, and lose its benefit.
- Android's driver (M10) gets this with its own `DriverLauncher`.

## Validation
- The second of two `crampet run` commands on the one-step flow takes under 7.5 s at the median, n=10, and the first
  is no slower than today.
- `crampet device`'s first screen takes under 5.5 s at the median with a driver ready, n=10.
- 50 separate `crampet run`s of the fixture's six flows pass, the last ten no slower than the first.
- `SIGKILL` of the command, then of the service, during a run: the next run passes, 10 of 10 each.
- Two runs with different secrets: neither is in any file under the store, or in the service's log, and the second
  gets a driver of its own.
- After an upgrade with an old service running, the next command passes, and the one after it is fast.

### Results (2026-12-27, #385)
Release build, iOS 27.2, on a Mac that was also building. Medians, n=10:

| | Without the service | With it | Bar |
|---|---|---|---|
| `crampet run`, one step | 11.4 s | first 10.8 s, second 6.9 s | first no slower, second < 7.5 s |
| `crampet device`, first screen | 9.35 s | 5.25 s | < 5.5 s |

- Repeats: 50 one-step runs and 10 runs of the six flows, all passed, instead of 50 runs of the six flows (~80 min).
  First and last ten one-step runs: 6.8 s and 6.7 s. The six flows took 100.5–104.4 s each, with no trend.
- `SIGKILL` of the command, then of the service: the next run passed 10 of 10 each, with one driver.
- After an upgrade (the same build at another path): the next command retired the old service and passed, 3 of 3, and
  the one after it took 6.9–7.0 s.
- Secrets: none in the store or in the service's environment. The check found an older leak, in Xcode's build records
  (#388).
