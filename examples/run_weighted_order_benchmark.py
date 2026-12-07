#!/usr/bin/env python3
"""Run the weighted order-polytope example serially and append resumable JSONL."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import resource
import statistics
import subprocess
import time


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--suite", nargs="+", choices=("small", "paper", "large"),
                        default=["paper", "large"])
    parser.add_argument("--case", help="select one named poset")
    parser.add_argument("--method", nargs="+", default=["unweighted"],
                        help="example method(s), e.g. brute unweighted")
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--timeout", type=float, default=120,
                        help="wall seconds per (poset, weight, method), including all repeats")
    parser.add_argument("--job-seconds", type=float, default=21600)
    args = parser.parse_args()
    if not (1 <= args.repeats <= 100 and 0 < args.timeout <= 21600 and 0 < args.job_seconds <= 21600):
        parser.error("require 1..100 repeats and positive time limits of at most six hours")
    args.binary = args.binary.resolve(strict=True)
    return args


def run_child(binary, flags, seconds):
    def limits():
        resource.setrlimit(resource.RLIMIT_AS, (8 * 1024**3,) * 2)
        cpu = max(1, math.ceil(seconds))
        resource.setrlimit(resource.RLIMIT_CPU, (cpu, cpu + 1))
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

    # The example is a single process. subprocess.run kills and reaps it on timeout.
    return subprocess.run([binary, *flags], capture_output=True, text=True, timeout=seconds,
                          preexec_fn=limits, env={"PATH": os.defpath, "LANG": "C.UTF-8",
                                                  "RAYON_NUM_THREADS": "1", "OMP_NUM_THREADS": "1"})


def measure(args, flags, case, method, seconds):
    started = time.monotonic()
    samples = []
    hstar = None
    status = "complete"
    detail = {}
    for _ in range(args.repeats):
        remaining = seconds - (time.monotonic() - started)
        if remaining <= 0:
            status = "timeout"
            break
        try:
            child = run_child(args.binary, [*flags, "--case", case["name"], "--weight",
                                            case["weight"], "--method", method], remaining)
        except subprocess.TimeoutExpired:
            status = "timeout"
            break
        if child.returncode:
            status = "error"
            detail["error"] = child.stderr[-2000:] or f"exit {child.returncode}"
            break
        row = json.loads(child.stdout)
        if (row["status"] != "complete" or row["method"] != method
                or any(row[k] != v for k, v in case.items())):
            raise ValueError(f"unexpected result for {case['name']} {case['weight']} {method}")
        if hstar is not None and hstar != row["hstar"]:
            raise ValueError(f"repeats disagree for {case['name']} {case['weight']} {method}")
        hstar = row["hstar"]
        samples.append(row["seconds"])
    return {"status": status, "hstar": hstar if status == "complete" else None,
            "seconds": statistics.median(samples) if status == "complete" else None,
            "samples_seconds": samples, "wall_seconds": time.monotonic() - started, **detail}


def check_result(row, expected):
    if row["status"] == "complete":
        key = (row["suite"], row["name"], row["weight"])
        hstar = row["hstar"]
        if len(hstar) != row["n"] + row["s"] + 1 or expected.setdefault(key, hstar) != hstar:
            raise ValueError(f"h* mismatch for {key}")
        if row["weight"] == "one" and sum(map(int, hstar)) != int(row["linear_extensions"]):
            raise ValueError(f"h*(1) differs from the extension count for {key}")


def main():
    args = arguments()
    deadline = time.monotonic() + args.job_seconds
    with args.binary.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    settings = {"binary_sha256": digest, "repeats": args.repeats, "timeout": args.timeout}
    done = set()
    expected = {}
    failed = False
    if args.output.exists():
        with args.output.open() as previous:
            for line in previous:
                row = json.loads(line)
                if any(row[k] != v for k, v in settings.items()):
                    raise SystemExit("output has a different binary or timing settings")
                check_result(row, expected)
                done.add((row["suite"], row["name"], row["weight"], row["method"]))
                failed |= row["status"] == "error"

    matched = False
    with args.output.open("a") as output:
        for suite in args.suite:
            flags = ["--suite", suite]
            listing = [*flags, "--list"]
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise SystemExit("job time limit reached; resume with the same output")
            catalog = run_child(args.binary, listing, min(120, remaining))
            catalog.check_returncode()
            cases = [json.loads(line) for line in catalog.stdout.splitlines()]
            models = {}
            for case in cases:
                models.setdefault(case["name"], {})[case["weight"]] = {
                    k: case[k] for k in ("s", "extension_subset_work")
                }
            for case in cases:
                if args.case and args.case != case["name"]:
                    continue
                for method in args.method:
                    if method == "unweighted" and case["weight"] != "one":
                        continue
                    if method == "brute" and case["n"] > 6:
                        continue
                    matched = True
                    key = (suite, case["name"], case["weight"], method)
                    if key in done:
                        continue
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise SystemExit("job time limit reached; resume with the same output")
                    result = measure(args, flags, case, method, min(args.timeout, remaining))
                    if result["status"] == "timeout" and remaining < args.timeout:
                        raise SystemExit("job time limit reached; resume with the same output")
                    row = {**case, "suite": suite, "method": method, **settings, **result}
                    if method == "unweighted":
                        row["weight_models"] = models[case["name"]]
                    check_result(row, expected)
                    output.write(json.dumps(row, separators=(",", ":")) + "\n")
                    output.flush()
                    os.fsync(output.fileno())
                    done.add(key)
                    failed |= row["status"] == "error"
    if not matched:
        raise SystemExit("no applicable case and method")
    if failed:
        raise SystemExit("one or more benchmark cases failed; see output")


if __name__ == "__main__":
    main()
