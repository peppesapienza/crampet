#!/usr/bin/env python3
"""Crampet vs Maestro vs agent-device on the fixture app. Driven by scripts/bench/run.sh.

Stdlib only. Every measurement is one NDJSON row in <out>/raw/<category>.ndjson; `summarize`
turns them into the tables of docs/benchmarks/<date>/README.md. Secrets come from the fixture's
.crampet/env/local.env and are scrubbed from every log this writes.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BENCH = ROOT / "scripts" / "bench"
PORTS = BENCH / "ports"
FIXTURE = ROOT / "fixtures" / "sample-ios-app"
BUNDLE_ID = "dev.crampet.fixtures.sampleapp"
TOOLS = ["crampet", "maestro", "agent-device"]
JOURNEYS = {
    # journey -> (crampet flow id, maestro/agent-device port file)
    "sign-in": ("auth.sign-in", "sign-in.yaml"),
    "details-sheet": ("home.details-sheet", "details-sheet.yaml"),
    "delete-card": ("pay.delete-card", "delete-card.yaml"),
}
# Fixture variants the app selects at launch (fixtures/sample-ios-app/README.md#variants), plus
# the patches scripts/bench/variants/ applies to a scratch copy of the fixture.
LAUNCH_VARIANTS = ["drift-renamed-ids", "drift-moved-button", "drift-copy-change", "drift-interstitial"]
PATCH_VARIANTS = ["wrapper-view", "reordered-list"]


# --- environment -------------------------------------------------------------------------------


class Ctx:
    def __init__(self, args: argparse.Namespace):
        self.udid: str = args.device
        self.out = Path(args.out).resolve()
        self.work = Path(args.work).resolve()
        self.crampet = Path(args.crampet_bin).resolve()
        self.n: int = args.n
        self.raw = self.out / "raw"
        self.logs = self.work / "logs"
        for d in (self.raw, self.logs, self.work):
            d.mkdir(parents=True, exist_ok=True)
        self.env_vars = read_env(FIXTURE / ".crampet" / "env" / "local.env")
        self.secrets = [v for k, v in self.env_vars.items() if k.startswith("SECRET_") and v]
        self.store = self.work / "store"
        self.project = self.work / "project"
        self.app = self.work / "SampleApp.app"

    @property
    def email(self) -> str:
        return self.env_vars.get("TEST_USER_EMAIL", "")

    @property
    def password(self) -> str:
        return self.env_vars.get("SECRET_TEST_USER_PASSWORD", "")

    def scrub(self, text: str) -> str:
        for s in self.secrets:
            text = text.replace(s, "<secret>")
        return text.replace(str(ROOT), "<repo>").replace(str(Path.home()), "~")

    def base_env(self) -> dict[str, str]:
        env = dict(os.environ)
        env.update(
            {
                "CRAMPET_STORE": str(self.store),
                "MAESTRO_CLI_NO_ANALYTICS": "1",
                "MAESTRO_CLI_ANALYSIS_NOTIFICATION_DISABLED": "true",
                "AGENT_DEVICE_NO_UPDATE_NOTIFIER": "1",
                # One build of agent-device's runner for every run, whichever daemon starts it.
                "AGENT_DEVICE_IOS_RUNNER_DERIVED_PATH": str(
                    Path.home() / ".agent-device" / "apple-runner" / "derived"
                ),
            }
        )
        return env


def read_env(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    if not path.exists():
        return values
    for line in path.read_text().splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        values[k.strip()] = v.strip().strip('"').strip("'")
    return values


def emit(ctx: Ctx, category: str, row: dict) -> None:
    row = {"at": time.strftime("%Y-%m-%dT%H:%M:%S"), "category": category, **row}
    with (ctx.raw / f"{category}.ndjson").open("a") as f:
        f.write(ctx.scrub(json.dumps(row, ensure_ascii=False)) + "\n")
    brief = {k: row[k] for k in ("tool", "case", "iter", "wall_ms", "passed") if k in row}
    print(json.dumps(brief), flush=True)


# --- process running with line timestamps and resource sampling ---------------------------------


def cpu_seconds(text: str) -> float:
    """ps's `time` ([[dd-]hh:]mm:ss.cc) in seconds."""
    days, _, rest = text.rpartition("-")
    total = 0.0
    for part in rest.split(":"):
        total = total * 60 + float(part)
    return total + (int(days) * 86400 if days else 0)


class Sampler:
    """CPU time and RSS of one run's processes, twice a second: the tool's process tree, and what
    runs inside this simulator. Scoped by process tree and udid, never by name alone: other
    sessions' simulators and drivers run on the same machine."""

    def __init__(self, udid: str, root_pid: int) -> None:
        self.udid, self.root = udid, root_pid
        self.first: dict[int, float] | None = None
        self.cpu: dict[int, tuple[str, float]] = {}
        self.rss: dict[str, int] = {}
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._loop, daemon=True)
        self._thread.start()

    def stop(self) -> dict[str, dict[str, float]]:
        self._stop.set()
        self._thread.join()
        result: dict[str, dict[str, float]] = {}
        for pid, (group, seconds) in self.cpu.items():
            row = result.setdefault(group, {"cpu_seconds": 0.0, "rss_peak_mb": 0.0})
            row["cpu_seconds"] += seconds - (self.first or {}).get(pid, 0.0)
        for group, row in result.items():
            row["cpu_seconds"] = round(row["cpu_seconds"], 2)
            row["rss_peak_mb"] = round(self.rss.get(group, 0) / 1024, 1)
        return result

    def _loop(self) -> None:
        while not self._stop.is_set():
            self._sample()
            self._stop.wait(0.5)

    def _sample(self) -> None:
        out = subprocess.run(["ps", "-axo", "pid=,ppid=,rss=,time=,args="], capture_output=True,
                             text=True).stdout
        procs = {}
        for line in out.splitlines():
            pid, ppid, rss, cpu, args = line.split(None, 4) + [""] * (5 - len(line.split(None, 4)))
            procs[int(pid)] = (int(ppid), int(rss), cpu_seconds(cpu), args)
        if self.first is None:
            self.first = {pid: cpu for pid, (_, _, cpu, _) in procs.items()}
        sims = {pid for pid, p in procs.items() if "launchd_sim" in p[3] and self.udid in p[3]}

        def under(pid: int, roots: set[int]) -> bool:
            while pid in procs and pid > 1:
                if pid in roots:
                    return True
                pid = procs[pid][0]
            return False

        totals: dict[str, int] = {}
        for pid, (_, rss, cpu, args) in procs.items():
            if under(pid, sims):
                if "/SampleApp.app/" in args:
                    group = "app"
                elif re.search(r"-Runner|snapshot-bridge|testmanagerd", args):
                    group = "on-device runner"
                else:
                    continue
            elif "xcodebuild" in args and (under(pid, {self.root}) or self.udid in args):
                group = "xcodebuild"
            elif under(pid, {self.root}) or "agent-device/dist/src/internal/daemon" in args:
                group = "host"
            else:
                continue
            self.cpu[pid] = (group, cpu)
            totals[group] = totals.get(group, 0) + rss
        for group, rss in totals.items():
            self.rss[group] = max(self.rss.get(group, 0), rss)


def run_cmd(ctx: Ctx, argv: list[str], log: Path, *, cwd: Path | None = None,
            timeout: float = 900, env: dict | None = None, stdin: str | None = None,
            sample: bool = False) -> dict:
    """Runs argv, timestamping each output line; returns wall time, exit code, lines."""
    env = env or ctx.base_env()
    lines: list[tuple[float, str]] = []
    t0 = time.monotonic()
    epoch0 = time.time()
    proc = subprocess.Popen(
        argv, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        stdin=subprocess.PIPE if stdin is not None else subprocess.DEVNULL, text=True,
        start_new_session=True,
    )
    sampler = Sampler(ctx.udid, proc.pid) if sample else None
    if stdin is not None:
        proc.stdin.write(stdin)
        proc.stdin.close()
    killer = threading.Timer(timeout, lambda: os.killpg(proc.pid, signal.SIGTERM))
    killer.start()
    for line in proc.stdout:
        lines.append((time.monotonic() - t0, line.rstrip("\n")))
    rc = proc.wait()
    killer.cancel()
    wall = time.monotonic() - t0
    resources = sampler.stop() if sampler else None
    log.parent.mkdir(parents=True, exist_ok=True)
    log.write_text(ctx.scrub("\n".join(f"{t:9.3f} {l}" for t, l in lines)) + "\n")
    return {
        "rc": rc, "wall_ms": round(wall * 1000), "lines": lines, "epoch0": epoch0,
        "resources": resources,
    }


# --- tool adapters ------------------------------------------------------------------------------


def prepare(ctx: Ctx) -> None:
    """A scratch copy of the fixture with the bench flows, and the app build the others install."""
    if ctx.project.exists():
        shutil.rmtree(ctx.project)
    shutil.copytree(FIXTURE, ctx.project, ignore=shutil.ignore_patterns("xcuserdata", "evals"))
    bench_flows = ctx.project / ".crampet" / "flows" / "bench"
    bench_flows.mkdir(parents=True, exist_ok=True)
    for f in (PORTS / "crampet").glob("*.flow.yaml"):
        shutil.copy(f, bench_flows / f.name)
    if not ctx.app.exists():
        dd = ctx.work / "dd-app"
        subprocess.run(
            ["xcodebuild", "-project", str(FIXTURE / "SampleApp.xcodeproj"), "-scheme", "SampleApp",
             "-destination", "generic/platform=iOS Simulator", "-derivedDataPath", str(dd),
             "CODE_SIGNING_ALLOWED=NO", "build", "-quiet"], check=True,
        )
        shutil.copytree(dd / "Build/Products/Debug-iphonesimulator/SampleApp.app", ctx.app)


def install_app(ctx: Ctx) -> None:
    # Crampet reinstalls its own build of the same sources; the others run what's installed.
    subprocess.run(["xcrun", "simctl", "install", ctx.udid, str(ctx.app)], check=True)


def crampet_run(ctx: Ctx, flow_id: str, tag: str, *, project: Path | None = None,
                extra: list[str] | None = None, sample: bool = False) -> dict:
    art = ctx.work / "artifacts" / "crampet" / tag
    if art.exists():
        shutil.rmtree(art)
    argv = [str(ctx.crampet), "run", "--flow", flow_id, "--env", "local", "--device-id", ctx.udid,
            "--heal", "off", "--artifacts-dir", str(art)] + (extra or [])
    r = run_cmd(ctx, argv, ctx.logs / "crampet" / f"{tag}.log", cwd=project or ctx.project,
                sample=sample)
    steps, error = [], None
    for ev_file in art.glob("*/events.ndjson"):
        for line in ev_file.read_text().splitlines():
            ev = json.loads(line).get("event", {})
            if "runStepResult" in ev:
                s = ev["runStepResult"]["step"]
                steps.append({"path": s.get("path"), "ms": s.get("durationMs"),
                              "status": s.get("status")})
                if s.get("status") == "failed" and error is None:
                    error = json.dumps(s.get("failure") or s)[:600]
    # Phase times off the CLI's own progress lines.
    phases = {}
    for t, l in r["lines"]:
        for key, pat in (("build_start", "Building the app"), ("device_start", "Preparing the simulator"),
                         ("executing", "Running on "), ("flow_done", "passed in"),
                         ("flow_done", "failed in")):
            if pat in l and key not in phases:
                phases[key] = round(t * 1000)
    first_step = next(((t, l) for t, l in r["lines"] if re.match(r"\s+[✓✗↷-] s1 ", l)), None)
    if first_step and steps:
        phases["first_action_done"] = round(first_step[0] * 1000)
    if error is None and r["rc"] != 0:
        error = ctx.scrub("\n".join(l for _, l in r["lines"][-15:]))[:800]
    return {"tool": "crampet", "wall_ms": r["wall_ms"], "passed": r["rc"] == 0, "rc": r["rc"],
            "steps": steps, "phases": phases, "error": error, "resources": r["resources"]}


def maestro_run(ctx: Ctx, port: Path, tag: str, *, sample: bool = False,
                env_extra: dict | None = None, options: tuple[str, ...] = ()) -> dict:
    out = ctx.work / "artifacts" / "maestro" / tag
    if out.exists():
        shutil.rmtree(out)
    argv = ["maestro", "--device", ctx.udid, "test", "--test-output-dir", str(out),
            "--debug-output", str(out / "debug"), "--flatten-debug-output", *options,
            "-e", f"TEST_USER_EMAIL={ctx.email}", "-e", f"TEST_USER_PASSWORD={ctx.password}"]
    for k, v in (env_extra or {}).items():
        argv += ["-e", f"{k}={v}"]
    argv.append(str(port))
    r = run_cmd(ctx, argv, ctx.logs / "maestro" / f"{tag}.log", cwd=port.parent, sample=sample)
    steps = []
    first_action_epoch = None
    for cj in out.rglob("commands*.json"):
        for c in json.loads(cj.read_text()):
            md = c.get("metadata", {})
            name = next(iter(c.get("command", {})), "?")
            if name in ("applyConfigurationCommand", "defineVariablesCommand", "runFlowCommand"):
                continue
            steps.append({"path": name.replace("Command", ""), "ms": md.get("duration"),
                          "status": md.get("status")})
            if name == "launchAppCommand" and first_action_epoch is None and md.get("timestamp"):
                first_action_epoch = (md["timestamp"] + (md.get("duration") or 0)) / 1000.0
    phases = {}
    if first_action_epoch:
        phases["launch_done"] = round((first_action_epoch - r["epoch0"]) * 1000)
    error = None
    if r["rc"] != 0:
        failed = [l for _, l in r["lines"] if "FAILED" in l or "Assertion" in l or "not found" in l]
        error = ctx.scrub("\n".join(failed[-6:]))[:800]
    return {"tool": "maestro", "wall_ms": r["wall_ms"], "passed": r["rc"] == 0, "rc": r["rc"],
            "steps": steps, "phases": phases, "error": error, "resources": r["resources"]}


AD_STEP = re.compile(r"^\s+(\[FAIL\] )?(.+?) \(line \d+, ([\d.]+)(ms|s)")


def agent_device_run(ctx: Ctx, port: Path, tag: str, *, sample: bool = False,
                     env_extra: dict | None = None, pinned: bool = True) -> dict:
    out = ctx.work / "artifacts" / "agent-device" / tag
    argv = ["agent-device", "test", str(port), "--maestro", "--udid", ctx.udid, "--platform", "ios",
            "--verbose", "--artifacts-dir", str(out),
            "-e", f"TEST_USER_EMAIL={ctx.email}", "-e", f"TEST_USER_PASSWORD={ctx.password}"]
    for k, v in (env_extra or {}).items():
        argv += ["-e", f"{k}={v}"]
    env = ctx.base_env()
    if not pinned:
        env.pop("AGENT_DEVICE_IOS_RUNNER_DERIVED_PATH")
    r = run_cmd(ctx, argv, ctx.logs / "agent-device" / f"{tag}.log", cwd=port.parent,
                sample=sample, env=env)
    steps = []
    for _, l in r["lines"]:
        m = AD_STEP.match(l)
        if m:
            ms = float(m.group(3)) * (1 if m.group(4) == "ms" else 1000)
            steps.append({"path": m.group(2).split(" ")[0], "ms": round(ms),
                          "status": "failed" if m.group(1) else "passed"})
    reported = next((float(m.group(1)) for _, l in r["lines"]
                     if (m := re.search(r"Test summary: .* in ([\d.]+)s", l))), None)
    phases = {}
    if reported is not None and steps:
        # Startup before the suite's clock starts, plus the first launchApp.
        phases["launch_done"] = round(r["wall_ms"] - reported * 1000 + steps[0]["ms"])
    error = None
    if r["rc"] != 0:
        failed = [l.strip() for _, l in r["lines"] if "Replay failed" in l or "[FAIL]" in l]
        error = ctx.scrub("\n".join(failed[:4]))[:800]
    return {"tool": "agent-device", "wall_ms": r["wall_ms"], "passed": r["rc"] == 0,
            "rc": r["rc"], "steps": steps, "phases": phases, "error": error,
            "resources": r["resources"]}


def run_journey(ctx: Ctx, tool: str, journey: str, tag: str, *, sample: bool = False,
                project: Path | None = None, launch_variant: str | None = None,
                maestro_dir: Path | None = None) -> dict:
    flow_id, port_name = JOURNEYS[journey]
    if tool == "crampet":
        proj = project or ctx.project
        if launch_variant:
            proj = variant_project(ctx, launch_variant)
        return crampet_run(ctx, flow_id, tag, project=proj, sample=sample)
    port_dir = maestro_dir or (PORTS / "maestro")
    if launch_variant:
        port_dir = variant_ports(ctx, launch_variant)
    port = port_dir / port_name
    if tool == "maestro":
        return maestro_run(ctx, port, tag, sample=sample)
    return agent_device_run(ctx, port, tag, sample=sample)


# --- variants (selector resilience) -------------------------------------------------------------


def variant_project(ctx: Ctx, variant: str) -> Path:
    """The scratch project with every flow launching the app in `variant` (an unchanged test)."""
    proj = ctx.work / f"project-{variant}"
    if not proj.exists():
        shutil.copytree(ctx.project, proj)
        for f in (proj / ".crampet" / "flows").rglob("*.flow.yaml"):
            text = f.read_text()
            text = text.replace('"-crampetDisableAnimations"]',
                                f'"-crampetDisableAnimations", "-crampetVariant", "{variant}"]')
            f.write_text(text)
    return proj


def variant_ports(ctx: Ctx, variant: str) -> Path:
    d = ctx.work / f"maestro-{variant}"
    if not d.exists():
        shutil.copytree(PORTS / "maestro", d)
        for f in d.glob("*.yaml"):
            text = f.read_text().replace(
                '"-crampetDisableAnimations": true',
                f'"-crampetDisableAnimations": true\n      "-crampetVariant": "{variant}"',
            )
            f.write_text(text)
    return d


def patched_fixture(ctx: Ctx, variant: str) -> tuple[Path, Path]:
    """A scratch copy of the fixture with scripts/bench/variants/<variant>.patch applied, built."""
    proj = ctx.work / f"project-{variant}"
    app = ctx.work / f"SampleApp-{variant}.app"
    if not proj.exists():
        shutil.copytree(ctx.project, proj)
        subprocess.run(["patch", "-p0", "-d", str(proj), "-i",
                        str(BENCH / "variants" / f"{variant}.patch")], check=True)
    if not app.exists():
        dd = ctx.work / f"dd-{variant}"
        subprocess.run(
            ["xcodebuild", "-project", str(proj / "SampleApp.xcodeproj"), "-scheme", "SampleApp",
             "-destination", "generic/platform=iOS Simulator", "-derivedDataPath", str(dd),
             "CODE_SIGNING_ALLOWED=NO", "build", "-quiet"], check=True,
        )
        shutil.copytree(dd / "Build/Products/Debug-iphonesimulator/SampleApp.app", app)
    return proj, app


# --- categories ---------------------------------------------------------------------------------


def warm_up(ctx: Ctx, tool: str, run) -> None:
    """Runs once unrecorded, retrying: a build killed under memory pressure must not land in a
    measured run."""
    for _ in range(3):
        if tool != "crampet":
            install_app(ctx)
        if run()["passed"]:
            return


def interleave(tools: list[str], n: int):
    """Yields (iteration, tool), rotating tools so background load hits each one alike."""
    for i in range(n):
        order = tools[i % len(tools):] + tools[: i % len(tools)]
        for t in order:
            yield i, t


def cat_flows(ctx: Ctx, tools: list[str], journeys: list[str]) -> None:
    for journey in journeys:
        for t in tools:
            warm_up(ctx, t, lambda: run_journey(ctx, t, journey, f"warmup-{journey}"))
        for i, t in interleave(tools, ctx.n):
            if t != "crampet":
                install_app(ctx)
            r = run_journey(ctx, t, journey, f"{journey}-{i}")
            emit(ctx, "flows", {"case": journey, "iter": i, **r})


def cat_coldstart(ctx: Ctx, tools: list[str]) -> None:
    """One-step flow: launch from a clean state, assert Home is there, exit."""
    ports = PORTS / "maestro" / "micro"
    for t in tools:
        warm_up(ctx, t, lambda: one_step(ctx, t, ports, "warmup"))
    for i, t in interleave(tools, ctx.n):
        if t != "crampet":
            install_app(ctx)
        r = one_step(ctx, t, ports, f"cold-{i}")
        emit(ctx, "coldstart", {"case": "one-step-flow", "iter": i, **r})
    if "crampet" in tools:
        watch_reruns(ctx)
    # The settings that matter most to each competitor's start, so neither is tuned in silence.
    for i in range(ctx.n if "maestro" in tools else 0):
        install_app(ctx)
        r = maestro_run(ctx, ports / "one-step.yaml", f"kept-driver-{i}",
                        options=("--no-reinstall-driver",))
        emit(ctx, "coldstart", {"case": "one-step-flow (--no-reinstall-driver)", "iter": i, **r})
    for i in range(min(ctx.n, 3) if "agent-device" in tools else 0):
        install_app(ctx)
        r = agent_device_run(ctx, ports / "one-step.yaml", f"defaults-{i}", pinned=False)
        emit(ctx, "coldstart", {"case": "one-step-flow (runner not pinned)", "iter": i, **r})


def watch_reruns(ctx: Ctx) -> None:
    """Reruns in one `crampet run --watch`, each from Enter to its summary (ADR-0019)."""
    argv = [str(ctx.crampet), "run", "--watch", "--flow", "bench.one-step", "--device-id", ctx.udid]
    p = subprocess.Popen(argv, cwd=ctx.project, env=ctx.base_env(), text=True, bufsize=1,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         start_new_session=True)
    lines: list[str] = []
    killer = threading.Timer(900 + 60 * ctx.n, p.kill)
    killer.start()

    def until_waiting() -> bool:
        passed = False
        for line in p.stdout:
            lines.append(line)
            passed = passed or line.endswith(": 1 passed\n")
            if line.startswith("Waiting for a change"):
                return passed
        raise RuntimeError("crampet run --watch ended")

    try:
        until_waiting()
        for i in range(ctx.n):
            t = time.monotonic()
            p.stdin.write("\n")
            p.stdin.flush()
            passed = until_waiting()
            emit(ctx, "coldstart", {"tool": "crampet", "case": "one-step-flow (--watch rerun)",
                                    "iter": i, "passed": passed,
                                    "wall_ms": round((time.monotonic() - t) * 1000)})
    finally:
        p.send_signal(signal.SIGINT)
        p.wait(timeout=60)
        killer.cancel()
        log = ctx.logs / "crampet" / "one-step-watch.log"
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_text(ctx.scrub("".join(lines)))


def one_step(ctx: Ctx, tool: str, ports: Path, tag: str) -> dict:
    if tool == "crampet":
        return crampet_run(ctx, "bench.one-step", f"one-step-{tag}")
    if tool == "maestro":
        return maestro_run(ctx, ports / "one-step.yaml", f"one-step-{tag}")
    return agent_device_run(ctx, ports / "one-step.yaml", f"one-step-{tag}")


def cat_interactive_start(ctx: Ctx, tools: list[str]) -> None:
    """Agent-style session start: until the first screen is readable."""
    for i in range(ctx.n + 1):
        for t in tools:
            if t == "crampet":
                ms = crampet_repl_start(ctx)
            elif t == "agent-device":
                subprocess.run(["agent-device", "close", "--udid", ctx.udid, "--platform", "ios"],
                               env=ctx.base_env(), capture_output=True)
                subprocess.run(["agent-device", "daemon", "stop"], env=ctx.base_env(),
                               capture_output=True)
                install_app(ctx)
                r = run_cmd(ctx, ["agent-device", "open", BUNDLE_ID, "--udid", ctx.udid,
                                  "--platform", "ios", "--relaunch", "--launch-args",
                                  "-crampetSkipLogin", "--launch-args",
                                  "-crampetDisableAnimations"],
                            ctx.logs / "agent-device" / f"open-{i}.log")
                ms = {"wall_ms": r["wall_ms"], "passed": r["rc"] == 0}
                subprocess.run(["agent-device", "close", "--udid", ctx.udid, "--platform", "ios"],
                               env=ctx.base_env(), capture_output=True)
            else:
                install_app(ctx)
                r = run_cmd(ctx, ["maestro", "--device", ctx.udid, "hierarchy"],
                            ctx.logs / "maestro" / f"hierarchy-cold-{i}.log")
                ms = {"wall_ms": r["wall_ms"], "passed": r["rc"] == 0}
            if i > 0:
                emit(ctx, "coldstart", {"tool": t, "case": "interactive-first-screen",
                                        "iter": i - 1, **ms})


class Repl:
    """`crampet device`: one tool call per line, a `crampet> ` prompt after each result."""

    def __init__(self, ctx: Ctx, launch_args: list[str]):
        argv = [str(ctx.crampet), "device", "--device-id", ctx.udid]
        for a in launch_args:
            argv += ["--launch-arg", a]
        self.t0 = time.monotonic()
        self.p = subprocess.Popen(argv, cwd=ctx.project, env=ctx.base_env(), text=True,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, bufsize=0)
        self.buf = ""

    def read_prompt(self, timeout: float = 600) -> str:
        deadline = time.monotonic() + timeout
        while "crampet> " not in self.buf:
            ch = self.p.stdout.read(1)
            if not ch:
                raise RuntimeError("crampet device exited: " + self.buf[-500:])
            self.buf += ch
            if time.monotonic() > deadline:
                raise TimeoutError(self.buf[-500:])
        out, self.buf = self.buf.split("crampet> ", 1)
        return out

    def call(self, line: str) -> tuple[float, str]:
        t = time.monotonic()
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()
        out = self.read_prompt()
        return (time.monotonic() - t) * 1000, out

    def close(self) -> None:
        try:
            self.p.stdin.write("quit\n")
            self.p.stdin.flush()
            self.p.wait(timeout=60)
        except Exception:
            self.p.kill()


def crampet_repl_start(ctx: Ctx) -> dict:
    repl = Repl(ctx, ["-crampetSkipLogin", "-crampetDisableAnimations"])
    try:
        repl.read_prompt()
        ms, out = repl.call("observe")
        total = (time.monotonic() - repl.t0) * 1000
        return {"wall_ms": round(total), "passed": "home.greeting" in out}
    finally:
        repl.close()


def ref_of(screen: str, pattern: str) -> str | None:
    for line in screen.splitlines():
        if re.search(pattern, line):
            m = re.search(r"\b(e\d+)\b", line)
            if m:
                return m.group(1)
    return None


def cat_actions(ctx: Ctx, tools: list[str], cases: set[str]) -> None:
    """Per-action latency. Two paths: the test runner (steps inside a flow) and the agent path
    (one command or tool call at a time, as an agent drives the device)."""
    micro = {"tap": "micro-tap", "assert": "micro-assert", "type": "micro-type",
             "tap+assert": "micro-pair", "type-unchanged": "micro-type-unchanged"}
    for action, name in micro.items():
        if cases and f"runner:{action}" not in cases:
            continue
        for t in tools:
            if action == "type-unchanged" and t != "crampet":
                continue  # what Crampet pays when an action changes nothing on screen
            if t != "crampet":
                install_app(ctx)
            if t == "crampet":
                r = crampet_run(ctx, f"bench.{name}", f"{name}")
            elif t == "maestro":
                r = maestro_run(ctx, PORTS / "maestro" / "micro" / f"{name}.yaml", name)
            else:
                r = agent_device_run(ctx, PORTS / "maestro" / "micro" / f"{name}.yaml", name)
            # Crampet's measured steps are m1..m30; the others' are every step of that kind.
            kind = {"tap": ("tapOn", "tapOnElement"), "assert": ("assertVisible", "assertCondition"),
                    "type": ("inputText",),
                    "type-unchanged": (),
                    "tap+assert": ("tapOn", "tapOnElement", "assertVisible", "assertCondition")}[action]
            samples = [s["ms"] for s in r["steps"] if s["ms"] is not None and (
                (s["path"] or "").startswith("m") if t == "crampet" else s["path"] in kind)]
            if action == "tap+assert":  # the pair, however a tool splits the waiting
                samples = [a + b for a, b in zip(samples[::2], samples[1::2])]
            emit(ctx, "actions", {"tool": t, "case": f"runner:{action}", "passed": r["passed"],
                                  "samples_ms": samples, "wall_ms": r["wall_ms"],
                                  "error": r.get("error")})
    if cases and not any(c.startswith("agent:") for c in cases):
        return
    for t in tools:
        if t == "crampet":
            actions_repl_crampet(ctx)
        elif t == "agent-device":
            actions_cli_agent_device(ctx)
        else:
            install_app(ctx)
            samples = []
            for i in range(min(ctx.n, 30)):
                r = run_cmd(ctx, ["maestro", "--device", ctx.udid, "hierarchy"],
                            ctx.logs / "maestro" / f"hierarchy-{i}.log")
                samples.append(r["wall_ms"])
            emit(ctx, "actions", {"tool": t, "case": "agent:snapshot", "passed": True,
                                  "samples_ms": samples})


def actions_repl_crampet(ctx: Ctx) -> None:
    n = max(ctx.n, 30)
    repl = Repl(ctx, ["-crampetSkipLogin", "-crampetDisableAnimations"])
    try:
        repl.read_prompt()
        snap = [repl.call("observe")[0] for _ in range(n)]
        emit(ctx, "actions", {"tool": "crampet", "case": "agent:snapshot", "passed": True,
                              "samples_ms": [round(x) for x in snap]})
        taps = []
        _, screen = repl.call("observe")
        while len(taps) < n:
            ref = ref_of(screen, r'\[button\] "Show details"')
            ms, screen = repl.call(f'tap {{"ref":"{ref}"}}')
            taps.append(ms)
            ref = ref_of(screen, r"id=details\.close")
            ms, screen = repl.call(f'tap {{"ref":"{ref}"}}')
            taps.append(ms)
        emit(ctx, "actions", {"tool": "crampet", "case": "agent:tap-settled", "passed": True,
                              "samples_ms": [round(x) for x in taps]})
        _, screen = repl.call("observe")
        ref = ref_of(screen, r'\[tab\] "Pay"')
        _, screen = repl.call(f'tap {{"ref":"{ref}"}}')
        scrolls = []
        for i in range(n):
            ms, _ = repl.call("scroll direction=" + ("down" if i % 2 == 0 else "up"))
            scrolls.append(ms)
        emit(ctx, "actions", {"tool": "crampet", "case": "agent:scroll", "passed": True,
                              "samples_ms": [round(x) for x in scrolls]})
    finally:
        repl.close()
    repl = Repl(ctx, ["-crampetTestMode", "-crampetDisableAnimations"])
    try:
        repl.read_prompt()
        _, screen = repl.call("observe")
        ref = ref_of(screen, r"welcome\.signIn")
        _, screen = repl.call(f'tap {{"ref":"{ref}"}}')
        _, screen = repl.call("observe")
        ref = ref_of(screen, r"signIn\.email")
        fills = []
        for i in range(n):
            ms, screen = repl.call(f'fill {{"ref":"{ref}","text":"bench{i}"}}')
            fills.append(ms)
            ref = ref_of(screen, r"signIn\.email") or ref
        emit(ctx, "actions", {"tool": "crampet", "case": "agent:type", "passed": True,
                              "samples_ms": [round(x) for x in fills]})
    finally:
        repl.close()


def actions_cli_agent_device(ctx: Ctx) -> None:
    n = max(ctx.n, 30)
    env = ctx.base_env()
    sel = ["--udid", ctx.udid, "--platform", "ios"]

    def ad(*args: str) -> tuple[float, int]:
        t = time.monotonic()
        p = subprocess.run(["agent-device", *args, *sel], env=env, capture_output=True, text=True,
                           timeout=300)
        return (time.monotonic() - t) * 1000, p.returncode

    install_app(ctx)
    ad("close")
    ad("open", BUNDLE_ID, "--relaunch", "--launch-args", "-crampetSkipLogin", "--launch-args",
       "-crampetDisableAnimations")
    res = {"agent:snapshot": [], "agent:tap-settled": [], "agent:tap": [], "agent:scroll": [],
           "agent:type": []}
    fails = {k: 0 for k in res}
    for _ in range(n):
        ms, rc = ad("snapshot", "-i")
        res["agent:snapshot"].append(ms)
        fails["agent:snapshot"] += rc != 0
    for i in range(n // 2):
        for target in ('label="Show details"', 'id="details.close"'):
            ms, rc = ad("press", target, "--settle")
            res["agent:tap-settled"].append(ms)
            fails["agent:tap-settled"] += rc != 0
    for i in range(n // 2):
        for target in ('label="Show details"', 'id="details.close"'):
            ms, rc = ad("press", target)
            res["agent:tap"].append(ms)
            fails["agent:tap"] += rc != 0
            ad("wait", 'id="details.close"' if "Show" in target else 'label="Show details"')
    ad("press", 'role="button" label="Pay"', "--settle")
    for i in range(n):
        ms, rc = ad("scroll", "down" if i % 2 == 0 else "up", "--settle")
        res["agent:scroll"].append(ms)
        fails["agent:scroll"] += rc != 0
    ad("close")
    install_app(ctx)
    ad("open", BUNDLE_ID, "--relaunch", "--launch-args", "-crampetTestMode", "--launch-args",
       "-crampetDisableAnimations")
    ad("press", 'id="welcome.signIn"', "--settle")
    for i in range(n):
        ms, rc = ad("fill", 'id="signIn.email"', f"bench{i}")
        res["agent:type"].append(ms)
        fails["agent:type"] += rc != 0
    ad("close")
    for case, samples in res.items():
        emit(ctx, "actions", {"tool": "agent-device", "case": case, "passed": fails[case] == 0,
                              "failures": fails[case], "samples_ms": [round(x) for x in samples]})


def cat_resources(ctx: Ctx, tools: list[str]) -> None:
    for i, t in interleave(tools, max(1, min(ctx.n, 3))):
        if t != "crampet":
            install_app(ctx)
        r = run_journey(ctx, t, "delete-card", f"resources-{i}", sample=True)
        emit(ctx, "resources", {"case": "delete-card", "iter": i, **r})


def cat_resilience(ctx: Ctx, tools: list[str], journeys: list[str]) -> None:
    for variant in LAUNCH_VARIANTS:
        for journey in journeys:
            for t in tools:
                if t != "crampet":
                    install_app(ctx)
                r = run_journey(ctx, t, journey, f"{variant}-{journey}", launch_variant=variant)
                emit(ctx, "resilience", {"case": f"{variant}/{journey}", "variant": variant,
                                         "journey": journey, **r})
    for variant in PATCH_VARIANTS:
        proj, app = patched_fixture(ctx, variant)
        for journey in journeys:
            for t in tools:
                if t != "crampet":
                    subprocess.run(["xcrun", "simctl", "install", ctx.udid, str(app)], check=True)
                r = run_journey(ctx, t, journey, f"{variant}-{journey}", project=proj)
                emit(ctx, "resilience", {"case": f"{variant}/{journey}", "variant": variant,
                                         "journey": journey, **r})
    install_app(ctx)


# --- authoring (LLM spend: keep under --budget) -------------------------------------------------

EVAL_EMAIL, EVAL_PASSWORD = "qa@example.com", "eval-password"  # the evals' fake credentials
AGENT_PROMPT = """You are writing an end-to-end test for the iOS app {bundle}, already installed on \
the iOS simulator with UDID {udid}. {drive}

The journey to test: {intent}

The app needs these launch arguments: {args}
Credentials, if the app asks: email {email}, password {password}.

When the journey works, write it with the Write tool as a Maestro-format YAML flow to ./flow.yaml: \
appId {bundle}; first a launchApp with clearState: true and arguments {maestro_args}; \
${{TEST_USER_EMAIL}} and ${{TEST_USER_PASSWORD}} for the credentials; end by asserting the \
journey's final state. Then verify it: {verify}
Fix it until it passes, then stop."""
# What differs between the two agents: how they drive the device, and how they check the flow.
AGENT_DRIVE = {
    "agent-device": (
        "Drive the device only with the agent-device CLI, always passing --udid {udid} --platform ios "
        "(run `agent-device help` first). Run each agent-device command alone in its Bash call: no "
        "pipes, chains or redirections, which are denied. Start with: agent-device open {bundle} "
        "--udid {udid} --platform ios --relaunch {open_args}",
        "close your session with `agent-device close --udid {udid} --platform ios`, then run "
        "`agent-device test ./flow.yaml --maestro --udid {udid} --platform ios "
        "-e TEST_USER_EMAIL={email} -e TEST_USER_PASSWORD={password}`."),
    "maestro": (
        "Drive the device only with the maestro MCP tools, on that device id.",
        "run the file's contents with the maestro MCP tools, with TEST_USER_EMAIL={email} and "
        "TEST_USER_PASSWORD={password} as its env."),
}


def cat_authoring(ctx: Ctx, tools: list[str], intents: list[str] | None, budget: float,
                  reruns: int) -> None:
    eval_set = json.loads((FIXTURE / "evals" / "authoring.json").read_text())["intents"]
    eval_set = [i for i in eval_set if not intents or i["id"] in intents]
    spent = sum(r.get("cost_usd", 0) for r in rows_of(ctx.raw, "authoring"))
    for intent in eval_set:  # a tool each in turn, so a cap that bites leaves pairs to compare
        for t in tools:
            # An intent costs up to ~$1 and Crampet's evals have no cap of their own.
            if spent + 1.0 > budget:
                print(f"budget: ${spent:.2f} spent, skipping {t} {intent['id']}", flush=True)
                continue
            spent += (author_crampet(ctx, [intent], reruns) if t == "crampet"
                      else author_with_claude(ctx, t, intent, min(1.0, budget - spent), reruns))
            print(f"spent ${spent:.2f}", flush=True)


def rows_of(raw: Path, cat: str) -> list[dict]:
    f = raw / f"{cat}.ndjson"
    return [json.loads(l) for l in f.read_text().splitlines()] if f.exists() else []


def author_crampet(ctx: Ctx, eval_set: list[dict], reruns: int) -> float:
    before = set((ROOT / ".build" / "evals").glob("authoring-*"))
    run_cmd(ctx, [str(ROOT / "scripts" / "evals.sh"), "--device", ctx.udid, "--intents",
                  ",".join(i["id"] for i in eval_set)],
            ctx.logs / "crampet" / "authoring-evals.log", cwd=ROOT, timeout=3 * 3600)
    new = sorted(set((ROOT / ".build" / "evals").glob("authoring-*")) - before)
    if not new:
        return 0.0
    report = json.loads((new[-1] / "report.json").read_text())
    total = 0.0
    for row in report.get("intents", []):
        rerun_passes = None
        flows = list((new[-1] / "flows" / row["id"]).rglob("*.flow.yaml"))
        if flows and reruns:
            rerun_passes = rerun_crampet_flow(ctx, flows[0], reruns)
        total += row.get("costUSD", 0) or 0
        emit(ctx, "authoring", {"tool": "crampet", "case": row["id"],
                                "passed": bool(row.get("saved")) and rerun_passes == reruns,
                                "saved": row.get("saved"), "rerun": row.get("rerun"),
                                "cost_usd": row.get("costUSD"),
                                "turns": row.get("turns"),
                                "wall_ms": row.get("wallClockMs"),
                                "reruns_passed": rerun_passes, "reruns": reruns,
                                "roles": row.get("roles"), "error": row.get("error"),
                                "flow": flows[0].read_text() if flows else None})
    return total


def rerun_crampet_flow(ctx: Ctx, flow: Path, n: int) -> int:
    proj = ctx.work / "project-authored"
    if proj.exists():
        shutil.rmtree(proj)
    shutil.copytree(ctx.project, proj)
    dest = proj / ".crampet" / "flows" / "authored"
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copy(flow, dest / flow.name)
    flow_id = re.search(r"^id: (.+)$", flow.read_text(), re.M).group(1).strip()
    env_file = proj / ".crampet" / "env" / "local.env"
    env_file.write_text(f"TEST_USER_EMAIL={EVAL_EMAIL}\nSECRET_TEST_USER_PASSWORD={EVAL_PASSWORD}\n")
    return sum(crampet_run(ctx, flow_id, f"authored-{flow_id}-{i}", project=proj)["passed"]
               for i in range(n))


def author_with_claude(ctx: Ctx, tool: str, intent: dict, budget: float, reruns: int) -> float:
    """Claude Code driving the tool itself, on the model Crampet's roles default to."""
    # Outside the repo, or the session would load this project's CLAUDE.md.
    work = Path(tempfile.mkdtemp(prefix=f"bench-authoring-{intent['id']}-"))
    install_app(ctx)
    args = intent.get("launchArguments", [])
    values = {"bundle": BUNDLE_ID, "udid": ctx.udid, "email": EVAL_EMAIL, "password": EVAL_PASSWORD,
              "open_args": " ".join(f"--launch-args {a}" for a in args)}
    drive, verify = (text.format(**values) for text in AGENT_DRIVE[tool])
    prompt = AGENT_PROMPT.format(
        **values, drive=drive, verify=verify, intent=intent["intent"], args=" ".join(args),
        maestro_args="{" + ", ".join(f'"{a}": true' for a in args) + "}")
    allowed = ["Read", "Write", "Edit"]
    servers = {}
    if tool == "maestro":
        allowed.append("mcp__maestro")
        servers["maestro"] = {"command": "maestro", "args": ["mcp"],
                              "env": {"MAESTRO_CLI_NO_ANALYTICS": "1"}}
    else:
        allowed.append("Bash(agent-device:*)")
    argv = ["claude", "-p", prompt, "--model", "sonnet", "--output-format", "json",
            "--max-budget-usd", f"{budget:.2f}",
            "--tools", "Read,Write,Edit" + ("" if tool == "maestro" else ",Bash"),
            "--mcp-config", json.dumps({"mcpServers": servers}), "--strict-mcp-config",
            "--permission-mode", "dontAsk", "--allowedTools", *allowed]
    tag = f"authoring-{intent['id']}-{time.strftime('%H%M%S')}"
    r = run_cmd(ctx, argv, ctx.logs / tool / f"{tag}.log", cwd=work, timeout=20 * 60)
    if tool == "agent-device":  # a session the agent left open holds the simulator
        for args_ in (["close", "--udid", ctx.udid, "--platform", "ios"], ["daemon", "stop"]):
            subprocess.run(["agent-device", *args_], cwd=work, env=ctx.base_env(),
                           capture_output=True)
    out = "\n".join(l for _, l in r["lines"])
    try:
        result = json.loads(out[out.index("{"):])
    except ValueError:
        result = {}
    flow = work / "flow.yaml"
    rerun_passes = None
    if flow.exists() and reruns:
        rerun_passes = 0
        creds = ["-e", f"TEST_USER_EMAIL={EVAL_EMAIL}", "-e", f"TEST_USER_PASSWORD={EVAL_PASSWORD}"]
        argv = (["maestro", "--device", ctx.udid, "test", *creds, str(flow)] if tool == "maestro" else
                ["agent-device", "test", str(flow), "--maestro", "--udid", ctx.udid, "--platform",
                 "ios", *creds])
        for i in range(reruns):
            install_app(ctx)
            rr = run_cmd(ctx, argv, ctx.logs / tool / f"{tag}-replay-{i}.log", cwd=work)
            rerun_passes += rr["rc"] == 0
    cost = float(result.get("total_cost_usd") or 0)
    usage = result.get("usage") or {}
    emit(ctx, "authoring", {
        "tool": tool, "case": intent["id"],
        "passed": flow.exists() and rerun_passes == reruns,
        "saved": flow.exists(), "cost_usd": round(cost, 4), "turns": result.get("num_turns"),
        "wall_ms": r["wall_ms"], "reruns_passed": rerun_passes, "reruns": reruns,
        "tokens": {k: usage.get(k) for k in ("input_tokens", "output_tokens",
                                             "cache_read_input_tokens",
                                             "cache_creation_input_tokens")},
        "subtype": result.get("subtype"), "denials": len(result.get("permission_denials") or []), "flow": flow.read_text() if flow.exists() else None,
    })
    return cost


# The intents that name a check, each false in the app variants/broken-checks.patch builds.
CHECKED_INTENTS = ["details-sheet", "settings-about"]


def replay_authored(ctx: Ctx, row: dict, tag: str, project: Path | None = None) -> dict:
    """Runs the flow an authoring row saved, on the app that's installed (Crampet: in `project`)."""
    if row["tool"] == "crampet":
        proj = project or ctx.project
        folder = proj / ".crampet" / "flows" / "authored"
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
        (folder / "authored.flow.yaml").write_text(row["flow"])
        flow_id = re.search(r"^id: (.+)$", row["flow"], re.M).group(1).strip()
        return crampet_run(ctx, flow_id, tag, project=proj)
    port = ctx.work / "authored" / f"{tag}.yaml"
    port.parent.mkdir(exist_ok=True)
    port.write_text(row["flow"])
    return (maestro_run if row["tool"] == "maestro" else agent_device_run)(ctx, port, tag)


def cat_authored(ctx: Ctx, tools: list[str], reruns: int) -> None:
    """What the authored tests are worth: do they replay from a clean start, and do they fail when
    the thing their intent asked to check is broken?"""
    authored = [r for r in rows_of(ctx.raw, "authoring") if r["tool"] in tools and r.get("flow")]
    broken, app = patched_fixture(ctx, "broken-checks")
    for n, row in enumerate(authored):
        tag = f"authored-{n}-{row['tool']}-{row['case']}"
        if row["tool"] == "maestro":  # its replays right after the MCP session raced its driver
            for i in range(reruns):
                install_app(ctx)
                r = replay_authored(ctx, row, f"{tag}-{i}")
                emit(ctx, "authored", {"case": f"replay/{row['case']}", "iter": i, "flow_row": n, **r})
        if row["case"] in CHECKED_INTENTS:
            if row["tool"] != "crampet":
                subprocess.run(["xcrun", "simctl", "install", ctx.udid, str(app)], check=True)
            r = replay_authored(ctx, row, f"{tag}-broken", broken)
            emit(ctx, "authored", {"case": f"broken/{row['case']}", "flow_row": n,
                                   "caught": not r["passed"], **r})
    install_app(ctx)


# --- summary ------------------------------------------------------------------------------------


def pct(values: list[float], p: float) -> float:
    s = sorted(values)
    if not s:
        return float("nan")
    k = (len(s) - 1) * p
    lo, hi = int(k), min(int(k) + 1, len(s) - 1)
    return s[lo] + (s[hi] - s[lo]) * (k - lo)


def stats_row(values: list[float], unit: float = 1000) -> str:
    if not values:
        return "| – | – | – | – | – |"
    v = [x / unit for x in values]
    mean = statistics.mean(v)
    cv = statistics.pstdev(v) / mean * 100 if len(v) > 1 and mean else 0
    f = ".2f" if unit == 1000 else ".0f"
    return (f"| {statistics.median(v):{f}} | {pct(v, 0.95):{f}} | {min(v):{f}} | {max(v):{f}} "
            f"| {cv:.0f}% |")


def summarize(out: Path) -> None:
    raw = out / "raw"

    def rows(cat: str) -> list[dict]:
        f = raw / f"{cat}.ndjson"
        return [json.loads(l) for l in f.read_text().splitlines()] if f.exists() else []

    for cat in ("coldstart", "flows"):
        data = rows(cat)
        if not data:
            continue
        print(f"\n### {cat}\n")
        print("| case | tool | n | pass | median s | p95 s | min s | max s | CV |")
        print("|---|---|---|---|---|---|---|---|---|")
        for case in sorted({r["case"] for r in data}):
            for tool in TOOLS:
                rs = [r for r in data if r["case"] == case and r["tool"] == tool]
                if not rs:
                    continue
                walls = [r["wall_ms"] for r in rs if r["passed"]]
                passed = sum(r["passed"] for r in rs)
                print(f"| {case} | {tool} | {len(rs)} | {passed}/{len(rs)} " + stats_row(walls))
    data = rows("actions")
    if data:
        print("\n### actions (per action, ms)\n")
        print("| case | tool | n | ok | median | p95 | min | max | CV |")
        print("|---|---|---|---|---|---|---|---|---|")
        for case in sorted({r["case"] for r in data}):
            for tool in TOOLS:
                rs = [r for r in data if r["case"] == case and r["tool"] == tool]
                if not rs:
                    continue
                samples = [s for r in rs for s in r.get("samples_ms", [])]
                ok = "yes" if all(r["passed"] for r in rs) else "no"
                print(f"| {case} | {tool} | {len(samples)} | {ok} " + stats_row(samples, 1))
    data = rows("resources")
    if data:
        print("\n### resources (delete-card; mean of runs)\n")
        print("| tool | processes | CPU s a run | peak RSS MB |")
        print("|---|---|---|---|")
        for tool in TOOLS:
            rs = [r for r in data if r["tool"] == tool and r.get("resources")]
            for g in sorted({g for r in rs for g in r["resources"]}):
                vals = [r["resources"][g] for r in rs if g in r["resources"]]
                print(f"| {tool} | {g} | {statistics.mean(v['cpu_seconds'] for v in vals):.1f} "
                      f"| {max(v['rss_peak_mb'] for v in vals):.0f} |")
    data = rows("resilience")
    if data:
        print("\n### resilience\n")
        print("| variant/journey | " + " | ".join(TOOLS) + " |")
        print("|---|" + "---|" * len(TOOLS))
        for case in sorted({r["case"] for r in data}):
            cells = []
            for tool in TOOLS:
                rs = [r for r in data if r["case"] == case and r["tool"] == tool]
                cells.append("–" if not rs else ("pass" if rs[-1]["passed"] else "FAIL"))
            print(f"| {case} | " + " | ".join(cells) + " |")


# --- entry --------------------------------------------------------------------------------------


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("command", choices=["run", "summarize"])
    ap.add_argument("--device", default="")
    ap.add_argument("--tool", default="all")
    ap.add_argument("--category", default="flows")
    ap.add_argument("--journeys", default=",".join(JOURNEYS))
    ap.add_argument("--n", type=int, default=10)
    ap.add_argument("--cases", default="", help="actions: only these cases (runner:type,agent:…)")
    ap.add_argument("--intents", default="", help="authoring: eval intent ids (default: all)")
    ap.add_argument("--budget", type=float, default=8.0, help="authoring: total LLM spend cap, USD")
    ap.add_argument("--reruns", type=int, default=3, help="authoring: replays of each authored test")
    ap.add_argument("--out", required=True)
    ap.add_argument("--work", default=str(ROOT / ".build" / "bench"))
    ap.add_argument("--crampet-bin", default=str(ROOT / "target" / "release" / "crampet"))
    args = ap.parse_args()
    if args.command == "summarize":
        summarize(Path(args.out))
        return 0
    if not args.device:
        ap.error("--device <udid> is required")
    ctx = Ctx(args)
    tools = TOOLS if args.tool == "all" else args.tool.split(",")
    journeys = args.journeys.split(",")
    prepare(ctx)
    for cat in args.category.split(","):
        {
            "coldstart": lambda: (cat_coldstart(ctx, tools), cat_interactive_start(ctx, tools)),
            "actions": lambda: cat_actions(ctx, tools, set(filter(None, args.cases.split(",")))),
            "flows": lambda: cat_flows(ctx, tools, journeys),
            "resources": lambda: cat_resources(ctx, tools),
            "resilience": lambda: cat_resilience(ctx, tools, journeys),
            "authored": lambda: cat_authored(ctx, tools, args.reruns),
            "authoring": lambda: cat_authoring(ctx, tools, args.intents.split(",") if args.intents
                                               else None, args.budget, args.reruns),
        }[cat]()
    return 0


if __name__ == "__main__":
    sys.exit(main())
