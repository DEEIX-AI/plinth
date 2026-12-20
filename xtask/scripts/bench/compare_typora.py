#!/usr/bin/env python3
"""Black-box performance benchmark comparing Plinth, Typora 1.14, and Typora 2.0-beta2."""

from __future__ import annotations

import concurrent.futures
import json
import os
import re
import signal
import statistics
import subprocess
import sys
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[3]
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
PROBE_BIN = str(TARGET / "plinth-bench-probe")
PROBE_SRC = Path(__file__).with_name("probe.swift")
PLINTH_BIN = str(TARGET / "release/plinth")
TYPORA1_APP = "/Applications/Typora.app"
TYPORA2_APP = "/Applications/Typora 2.app"
CORPUS_DIR = TARGET / "plinth-bench-corpus"
RESULTS_JSON = CORPUS_DIR / "results.json"

RUNS_PER_CASE = 3
SCROLL_FILES = {"medium_200kb.md", "large_1mb.md"}


@dataclass(frozen=True)
class TargetApp:
    name: str
    kind: str  # "plinth" | "typora1" | "typora2"
    exec_match: str
    bundle_id: str | None


TARGETS = [
    TargetApp(
        name="Plinth (release)",
        kind="plinth",
        exec_match=PLINTH_BIN,
        bundle_id=None,
    ),
    TargetApp(
        name="Typora 1.14.18",
        kind="typora1",
        exec_match=f"{TYPORA1_APP}/Contents/MacOS/Typora",
        bundle_id="abnerworks.Typora",
    ),
    TargetApp(
        name="Typora 2.0.0-beta2",
        kind="typora2",
        exec_match=f"{TYPORA2_APP}/Contents/MacOS/Typora",
        bundle_id="io.appmakes.typora",
    ),
]


def ensure_probe_compiled() -> None:
    TARGET.mkdir(parents=True, exist_ok=True)
    if (
        not os.path.exists(PROBE_BIN)
        or os.path.getmtime(PROBE_SRC) > os.path.getmtime(PROBE_BIN)
    ):
        print(f"Compiling {PROBE_SRC} -> {PROBE_BIN}...")
        subprocess.run(
            ["swiftc", "-O", "-parse-as-library", PROBE_SRC, "-o", PROBE_BIN],
            check=True,
        )


def build_section(idx: int) -> str:
    return (
        f"## Section {idx}: System Architecture and Performance Notes\n\n"
        f"In benchmark iteration **{idx}**, we evaluate parsing throughput, glyph shaping, "
        f"line wrapping, and incremental viewport redraws. Typical documents mix prose, "
        f"`inline_identifiers`, [reference links](https://example.com/spec/{idx}), and "
        f"structural blocks.\n\n"
        f"> Note {idx}: Latency spikes under 16 ms keep 60 Hz scrolling smooth; under 8.3 ms "
        f"preserves 120 Hz ProMotion cadence.\n\n"
        f"- Item {idx}.1: UTF-8 byte offsets map to rope line indices in O(log N).\n"
        f"  - Sub-item {idx}.1a: Viewport culling skips off-screen paragraphs.\n"
        f"  - Sub-item {idx}.1b: Glyph atlas caches rasterized subpixel bitmaps.\n"
        f"- Item {idx}.2: Background syntax highlighting avoids blocking keystrokes.\n\n"
        f"| Metric | Target | Baseline | Notes |\n"
        f"| --- | --- | --- | --- |\n"
        f"| Cold Open ({idx}) | < 300 ms | 450 ms | Includes window creation |\n"
        f"| Scroll Hitch | < 2 ms/s | 12 ms/s | 60 Hz wheel stream |\n"
        f"| Physical Footprint | < 120 MB | 380 MB | Main + helper processes |\n\n"
        f"```rust\n"
        f"pub fn benchmark_step_{idx}(lines: &[&str]) -> usize {{\n"
        f"    let mut acc = 0usize;\n"
        f"    for (i, line) in lines.iter().enumerate() {{\n"
        f"        acc = acc.wrapping_add(line.len() ^ (i + {idx}));\n"
        f"    }}\n"
        f"    acc\n"
        f"}}\n"
        f"```\n\n"
    )


def generate_corpus() -> list[Path]:
    CORPUS_DIR.mkdir(parents=True, exist_ok=True)
    specs = [
        ("small_10kb.md", 10 * 1024),
        ("medium_200kb.md", 200 * 1024),
        ("large_1mb.md", 1024 * 1024),
        ("huge_5mb.md", 5 * 1024 * 1024),
    ]
    paths: list[Path] = []
    for filename, target_bytes in specs:
        p = CORPUS_DIR / filename
        if p.exists() and abs(p.stat().st_size - target_bytes) < 4096:
            paths.append(p)
            continue
        chunks = [f"# Benchmark Corpus: {filename}\n\n"]
        size = len(chunks[0].encode("utf-8"))
        idx = 1
        while size < target_bytes:
            sec = build_section(idx)
            chunks.append(sec)
            size += len(sec.encode("utf-8"))
            idx += 1
        p.write_text("".join(chunks), encoding="utf-8")
        paths.append(p)
    return paths


def list_processes() -> list[tuple[int, int, str]]:
    """Return list of (pid, ppid, command_with_args)."""
    out = subprocess.check_output(
        ["ps", "-axo", "pid=,ppid=,args="],
        text=True,
        errors="replace",
    )
    procs: list[tuple[int, int, str]] = []
    for line in out.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split(None, 2)
        if len(parts) < 3:
            continue
        try:
            pid = int(parts[0])
            ppid = int(parts[1])
        except ValueError:
            continue
        procs.append((pid, ppid, parts[2]))
    return procs


def snapshot_webkit_pids() -> set[int]:
    pids: set[int] = set()
    for pid, _ppid, cmd in list_processes():
        if "com.apple.WebKit." in cmd:
            pids.add(pid)
    return pids


def find_target_pids(target: TargetApp) -> list[int]:
    procs = list_processes()
    matched: list[int] = []
    for pid, _ppid, cmd in procs:
        exe = cmd.split(" -", 1)[0].strip()
        if target.kind == "plinth":
            if cmd.startswith(PLINTH_BIN):
                matched.append(pid)
        else:
            if cmd.startswith(target.exec_match) or exe == target.exec_match:
                matched.append(pid)
    return matched


def collect_process_tree_and_helpers(
    main_pid: int, baseline_webkit_pids: set[int]
) -> tuple[list[int], list[str]]:
    procs = list_processes()
    children_by_ppid: dict[int, list[int]] = {}
    cmd_by_pid: dict[int, str] = {}
    for pid, ppid, cmd in procs:
        children_by_ppid.setdefault(ppid, []).append(pid)
        cmd_by_pid[pid] = cmd

    descendants: list[int] = []
    queue = [main_pid]
    seen = {main_pid}
    while queue:
        cur = queue.pop(0)
        for child in children_by_ppid.get(cur, []):
            if child not in seen:
                seen.add(child)
                descendants.append(child)
                queue.append(child)

    webkit_helpers: list[int] = []
    for pid, _ppid, cmd in procs:
        if "com.apple.WebKit." in cmd and pid not in baseline_webkit_pids and pid not in seen:
            webkit_helpers.append(pid)
            seen.add(pid)

    helper_pids = descendants + webkit_helpers
    helper_names = [os.path.basename(cmd_by_pid[p].split()[0]) for p in helper_pids if p in cmd_by_pid]
    return helper_pids, helper_names


def terminate_target(target: TargetApp) -> None:
    pids = find_target_pids(target)
    if not pids:
        return
    if target.bundle_id:
        subprocess.run(
            ["osascript", "-e", f'tell application id "{target.bundle_id}" to quit'],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    else:
        for pid in pids:
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass

    deadline = time.monotonic() + 3.0
    while time.monotonic() < deadline:
        if not find_target_pids(target):
            break
        time.sleep(0.1)

    for pid in find_target_pids(target):
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    time.sleep(0.5)


def parse_top_mem_mb(raw: str) -> float:
    s = raw.strip().rstrip("+-")
    m = re.match(r"^([0-9]+(?:\.[0-9]+)?)([BKMG]?)$", s, re.IGNORECASE)
    if not m:
        return 0.0
    val = float(m.group(1))
    unit = m.group(2).upper()
    if unit == "G":
        return val * 1024.0
    if unit == "M" or unit == "":
        return val
    if unit == "K":
        return val / 1024.0
    if unit == "B":
        return val / (1024.0 * 1024.0)
    return val


def sample_top_series(pid: int, samples: int = 1, interval_s: int = 1) -> list[dict[str, float]]:
    cmd = ["top", "-l", str(samples)]
    if samples > 1:
        cmd += ["-s", str(interval_s)]
    cmd += ["-pid", str(pid), "-stats", "pid,command,mem,cpu,idlew"]
    try:
        out = subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL)
    except subprocess.CalledProcessError:
        return []

    rows: list[dict[str, float]] = []
    for line in out.splitlines():
        parts = line.strip().split()
        if not parts or not parts[0].isdigit():
            continue
        if int(parts[0]) != pid or len(parts) < 5:
            continue
        mem_str = parts[-3]
        cpu_str = parts[-2]
        idlew_str = parts[-1].rstrip("+-")
        try:
            rows.append(
                {
                    "mem_mb": parse_top_mem_mb(mem_str),
                    "cpu_pct": float(cpu_str),
                    "idlew": float(idlew_str) if idlew_str.isdigit() else 0.0,
                }
            )
        except ValueError:
            continue
    return rows


def sample_top_single(pid: int, samples: int = 1, interval_s: int = 1) -> dict[str, float] | None:
    rows = sample_top_series(pid, samples=samples, interval_s=interval_s)
    return rows[-1] if rows else None


def sample_pids_series(pids: list[int], samples: int = 4, interval_s: int = 1) -> dict[int, list[dict[str, float]]]:
    if not pids:
        return {}
    results: dict[int, list[dict[str, float]]] = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=min(8, len(pids))) as pool:
        futs = {pool.submit(sample_top_series, p, samples, interval_s): p for p in pids}
        for fut in concurrent.futures.as_completed(futs):
            p = futs[fut]
            res = fut.result()
            if res:
                results[p] = res
    return results


def sample_pids_metrics(pids: list[int], samples: int = 1, interval_s: int = 1) -> dict[int, dict[str, float]]:
    if not pids:
        return {}
    results: dict[int, dict[str, float]] = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=min(8, len(pids))) as pool:
        futs = {pool.submit(sample_top_single, p, samples, interval_s): p for p in pids}
        for fut in concurrent.futures.as_completed(futs):
            p = futs[fut]
            res = fut.result()
            if res is not None:
                results[p] = res
    return results


def sum_mem_mb(main_pid: int, helper_pids: list[int]) -> tuple[float, float, float]:
    all_pids = [main_pid] + helper_pids
    stats = sample_pids_metrics(all_pids, samples=1)
    main_mb = stats.get(main_pid, {}).get("mem_mb", 0.0)
    helpers_mb = sum(stats.get(p, {}).get("mem_mb", 0.0) for p in helper_pids)
    return round(main_mb, 2), round(helpers_mb, 2), round(main_mb + helpers_mb, 2)


def run_single_trial(target: TargetApp, filepath: Path, do_scroll: bool) -> dict[str, Any]:
    terminate_target(target)
    baseline_webkit = snapshot_webkit_pids()

    t0 = time.monotonic()
    proc: subprocess.Popen[bytes] | None = None
    if target.kind == "plinth":
        proc = subprocess.Popen(
            [PLINTH_BIN, "-n", str(filepath)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        main_pid = proc.pid
    elif target.kind == "typora1":
        subprocess.Popen(
            ["open", "-a", TYPORA1_APP, str(filepath)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        main_pid = 0
    else:
        subprocess.Popen(
            ["open", "-a", TYPORA2_APP, str(filepath)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        main_pid = 0

    if main_pid == 0:
        deadline = t0 + 10.0
        while time.monotonic() < deadline:
            pids = find_target_pids(target)
            if pids:
                main_pid = pids[0]
                break
            time.sleep(0.01)
    if main_pid == 0:
        raise RuntimeError(f"Failed to find PID for {target.name}")

    pid_offset_ms = (time.monotonic() - t0) * 1000.0
    probe_cmd = [PROBE_BIN, "wait-render", "--pid", str(main_pid), "--timeout", "20"]
    if target.kind in ("typora1", "typora2"):
        probe_cmd += ["--title-contains", filepath.name]
    probe_out = subprocess.check_output(probe_cmd, text=True)
    render_info = json.loads(probe_out.strip())

    def adj(val: float | None) -> float | None:
        return round(val + pid_offset_ms, 1) if val is not None else None

    window_ms = adj(render_info.get("window_ms"))
    first_paint_ms = adj(render_info.get("first_paint_ms"))
    stable_ms = adj(render_info.get("stable_ms"))
    wid = render_info.get("window_id")

    time.sleep(1.5)
    helper_pids, helper_names = collect_process_tree_and_helpers(main_pid, baseline_webkit)
    mem_main_mb, mem_helpers_mb, mem_total_mb = sum_mem_mb(main_pid, helper_pids)

    scroll_info: dict[str, Any] | None = None
    peak_scroll_cpu = None
    mem_after_scroll_mb = None

    if do_scroll and wid is not None:
        all_pids = [main_pid] + helper_pids
        series_holder: dict[int, list[dict[str, float]]] = {}

        def poll_cpu() -> None:
            # top -l 4 -s 1 spans ~3s matching scroll-bench duration; samples[1:] have real CPU deltas.
            series_holder.update(sample_pids_series(all_pids, samples=4, interval_s=1))

        cpu_thread = threading.Thread(target=poll_cpu, daemon=True)
        cpu_thread.start()
        try:
            s_out = subprocess.check_output(
                [
                    PROBE_BIN,
                    "scroll-bench",
                    "--pid",
                    str(main_pid),
                    "--window-id",
                    str(wid),
                    "--duration",
                    "3.0",
                ],
                text=True,
            )
            scroll_info = json.loads(s_out.strip())
        finally:
            cpu_thread.join(timeout=5.0)

        # Sum %CPU per time slice (skip sample index 0 which is always 0.0 in top) and take peak.
        max_len = max((len(v) for v in series_holder.values()), default=0)
        slice_totals: list[float] = []
        for idx in range(1, max_len):
            slice_totals.append(
                sum(v[idx]["cpu_pct"] for v in series_holder.values() if idx < len(v))
            )
        peak_scroll_cpu = round(max(slice_totals), 1) if slice_totals else 0.0
        _, _, mem_after_scroll_mb = sum_mem_mb(main_pid, helper_pids)

    # Idle check: wait 2s then sample 3s window via top -l 2 -s 3.
    time.sleep(2.0)
    idle_stats = sample_pids_metrics([main_pid] + helper_pids, samples=2, interval_s=3)
    idle_cpu_pct = round(sum(v["cpu_pct"] for v in idle_stats.values()), 2)
    idle_wakeups = round(sum(v["idlew"] for v in idle_stats.values()), 1)

    terminate_target(target)
    if proc is not None:
        try:
            proc.wait(timeout=1.0)
        except subprocess.TimeoutExpired:
            pass

    return {
        "target": target.name,
        "file": filepath.name,
        "file_bytes": filepath.stat().st_size,
        "main_pid": main_pid,
        "helper_pids": helper_pids,
        "helper_names": helper_names,
        "window_title": render_info.get("window_title"),
        "window_size": f"{int(render_info.get('width', 0))}x{int(render_info.get('height', 0))}",
        "window_ms": window_ms,
        "first_paint_ms": first_paint_ms,
        "stable_ms": stable_ms,
        "timed_out": render_info.get("timed_out", False),
        "mem_main_mb": mem_main_mb,
        "mem_helpers_mb": mem_helpers_mb,
        "mem_total_mb": mem_total_mb,
        "scroll": scroll_info,
        "peak_scroll_cpu_pct": peak_scroll_cpu,
        "mem_after_scroll_mb": mem_after_scroll_mb,
        "idle_cpu_pct": idle_cpu_pct,
        "idle_wakeups": idle_wakeups,
    }


def med(values: list[float | None]) -> float | None:
    clean = [v for v in values if v is not None]
    if not clean:
        return None
    return round(float(statistics.median(clean)), 2)


def aggregate_trials(trials: list[dict[str, Any]]) -> dict[str, Any]:
    first = trials[0]
    scroll_trials = [t["scroll"] for t in trials if t.get("scroll")]
    return {
        "target": first["target"],
        "file": first["file"],
        "runs": len(trials),
        "window_ms": med([t["window_ms"] for t in trials]),
        "first_paint_ms": med([t["first_paint_ms"] for t in trials]),
        "stable_ms": med([t["stable_ms"] for t in trials]),
        "mem_main_mb": med([t["mem_main_mb"] for t in trials]),
        "mem_helpers_mb": med([t["mem_helpers_mb"] for t in trials]),
        "mem_total_mb": med([t["mem_total_mb"] for t in trials]),
        "visual_fps": med([s.get("visual_fps") for s in scroll_trials]) if scroll_trials else None,
        "p95_frame_gap_ms": med([s.get("p95_frame_gap_ms") for s in scroll_trials]) if scroll_trials else None,
        "max_stall_ms": med([s.get("max_stall_ms") for s in scroll_trials]) if scroll_trials else None,
        "peak_scroll_cpu_pct": med([t["peak_scroll_cpu_pct"] for t in trials]),
        "mem_after_scroll_mb": med([t["mem_after_scroll_mb"] for t in trials]),
        "idle_cpu_pct": med([t["idle_cpu_pct"] for t in trials]),
        "idle_wakeups": med([t["idle_wakeups"] for t in trials]),
        "helper_names": sorted({n for t in trials for n in t.get("helper_names", [])}),
        "window_titles": [t.get("window_title") for t in trials],
    }


def fmt(v: float | None, suffix: str = "") -> str:
    if v is None:
        return "-"
    if isinstance(v, float) and v.is_integer():
        return f"{int(v)}{suffix}"
    return f"{v:.1f}{suffix}"


def print_summary_table(summaries: list[dict[str, Any]]) -> None:
    print("\n### Benchmark Summary (Median of 3 runs)\n")
    headers = [
        "File",
        "App",
        "First Paint",
        "Stable Render",
        "Mem Main",
        "Mem Helpers",
        "Mem Total",
        "Scroll FPS",
        "P95 Gap",
        "Peak Scroll CPU",
        "Idle CPU",
    ]
    print("| " + " | ".join(headers) + " |")
    print("| " + " | ".join(["---"] * len(headers)) + " |")
    for s in summaries:
        row = [
            s["file"],
            s["target"],
            fmt(s["first_paint_ms"], " ms"),
            fmt(s["stable_ms"], " ms"),
            fmt(s["mem_main_mb"], " MB"),
            fmt(s["mem_helpers_mb"], " MB"),
            fmt(s["mem_total_mb"], " MB"),
            fmt(s["visual_fps"], " fps"),
            fmt(s["p95_frame_gap_ms"], " ms"),
            fmt(s["peak_scroll_cpu_pct"], "%"),
            fmt(s["idle_cpu_pct"], "%"),
        ]
        print("| " + " | ".join(row) + " |")


def main() -> int:
    ensure_probe_compiled()
    corpus = generate_corpus()
    print("Generated corpus:")
    for p in corpus:
        print(f"  {p.name}: {p.stat().st_size / 1024:.1f} KB")

    all_trials: list[dict[str, Any]] = []
    summaries: list[dict[str, Any]] = []

    try:
        for filepath in corpus:
            do_scroll = filepath.name in SCROLL_FILES
            for target in TARGETS:
                trials: list[dict[str, Any]] = []
                for r in range(1, RUNS_PER_CASE + 1):
                    print(
                        f"[{filepath.name}] {target.name} (run {r}/{RUNS_PER_CASE})...",
                        flush=True,
                    )
                    res = run_single_trial(target, filepath, do_scroll=do_scroll)
                    trials.append(res)
                    all_trials.append(res)
                    print(
                        f"  -> title={res['window_title']!r} size={res['window_size']} "
                        f"paint={res['first_paint_ms']}ms stable={res['stable_ms']}ms "
                        f"mem={res['mem_total_mb']}MB (main={res['mem_main_mb']} + helper={res['mem_helpers_mb']}) "
                        f"helpers={res['helper_names']} idle={res['idle_cpu_pct']}%",
                        flush=True,
                    )
                    if res["scroll"]:
                        sc = res["scroll"]
                        print(
                            f"     scroll: fps={sc['visual_fps']} p95_gap={sc['p95_frame_gap_ms']}ms "
                            f"max_stall={sc['max_stall_ms']}ms peak_cpu={res['peak_scroll_cpu_pct']}% "
                            f"mem_after={res['mem_after_scroll_mb']}MB",
                            flush=True,
                        )
                summaries.append(aggregate_trials(trials))
    finally:
        for target in TARGETS:
            terminate_target(target)

    payload = {
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "runs_per_case": RUNS_PER_CASE,
        "summaries": summaries,
        "trials": all_trials,
    }
    RESULTS_JSON.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"\nSaved raw results to {RESULTS_JSON}")
    print_summary_table(summaries)
    return 0


if __name__ == "__main__":
    sys.exit(main())
