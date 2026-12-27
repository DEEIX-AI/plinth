"""Offline Markdown drift check. No downloads or automatic baseline updates."""
import argparse
from collections import Counter
import hashlib
import html
import json
from pathlib import Path
import re
import subprocess
import sys

BASE = Path(__file__).with_name("markdown_baseline.json")
IDS = [f"{suite}{i}" for suite, n in (("cm", 652), ("gfm", 672)) for i in range(1, n + 1)]
AUTO = {f"gfm{i}" for i in range(621, 632)}
MODES = ("document", "editing")
POINTS = ("first", "end", "tail")
CORPUS = "9847bd8314aa8f4dfa9fdaf4f5e8a127a35dfe44353d9122fe5254a910cfde48"


def digest(value):
    if not isinstance(value, str):
        value = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(value.encode()).hexdigest()


def examples(path):
    """Read local spec examples. Reject any variation after normalization."""
    text = path.read_text(encoding="utf-8")
    if text.lstrip().startswith("["):
        for example in json.loads(text):
            yield example["markdown"], example["html"]
    else:
        # CommonMark's source uses fenced examples separated by a dot.
        pattern = r"^`{32} example\n(.*?)^\.\n(.*?)^`{32}$"
        yield from re.findall(pattern, text.split("<!-- END TESTS -->", 1)[0], re.M | re.S)


def load_cases(path=None, sources=None):
    # Only the pinned fixture uses arrow placeholders. Never rewrite user notes.
    if sources:
        rows = [(f"{suite}{i}", md, expected)
                for suite, source in zip(("cm", "gfm"), sources, strict=True)
                for i, (md, expected) in enumerate(examples(source), 1)]
    else:
        rows = [(r["id"], r["markdown"], r["html"])
                for r in json.loads(path.read_text(encoding="utf-8"))]
    cases = [(i, md.replace("→", "\t"), h.replace("→", "\t")) for i, md, h in rows]
    if [r[0] for r in cases] != IDS or digest(cases) != CORPUS:
        raise ValueError("missing, reordered or changed CommonMark/GFM fixtures")
    return cases


def baseline():
    data = json.loads(BASE.read_text(encoding="utf-8"))
    known, edits = {}, {}
    for key, (reason, sha) in data["differences"].items():
        case, profile = key.split("/")
        if case not in IDS or not reason or not re.fullmatch("[0-9a-f]{64}", sha):
            raise ValueError(key)
        for name in profile.split(","):
            if name == "preview" and case not in AUTO:
                raise ValueError(key)
            if name not in ("html", "strict", "preview") or (case, name) in known:
                raise ValueError(key)
            known[case, name] = (reason, sha)
    for key, cases in data["refusals"].items():
        modes, mask = key.split("/")
        if not re.fullmatch("[=R]{3}", mask):
            raise ValueError(key)
        for mode in modes.split(","):
            for case in cases:
                if case not in IDS or mode not in MODES or (case, mode) in edits:
                    raise ValueError((case, mode))
                edits[case, mode] = mask
    return known, edits


def expected_links(source, expected):
    # These eleven pinned GFM examples contain only plain-text anchors.
    links, cursor = [], 0
    for href, label in re.findall(r'<a href="([^"]+)">([^<]+)</a>', expected):
        label = html.unescape(label)
        at = source.index(label, cursor)
        cursor = at + len(label)
        links.append([len(source[:at].encode()), len(source[:cursor].encode()),
                      "external", html.unescape(href), label])
    if not links or len(links) != expected.count("<a "):
        raise ValueError("review autolink oracle")
    return links


def compare(cases, rows, known, masks):
    changes, pending, counts = [], Counter(), Counter()
    for (case, source, expected), row in zip(cases, rows, strict=True):
        if row["id"] != case or row["source"] != source:
            raise ValueError(f"wrong ID or source at {case}")
        goals = {"html": expected, "strict": expected}
        if case in AUTO:
            goals["preview"] = expected_links(source, expected)
        for profile, want in goals.items():
            actual = row["links" if profile == "preview" else profile]
            if type(actual) is not type(want):
                raise ValueError(f"missing output at {case}/{profile}")
            prior = known.get((case, profile))
            if actual == want:
                counts[profile + ".exact"] += 1
                if prior:
                    changes.append(["resolved", case, profile, prior[0], digest(want)])
            else:
                got = digest(actual)
                pending[profile + "/" + (prior[0] if prior and prior[1] == got else "unknown")] += 1
                if not prior or prior[1] != got:
                    changes.append(["changed" if prior else "new", case, profile, digest(want), got])
        for mode in MODES:
            states = row[mode]
            if not re.fullmatch("[=R!]{3}", states):
                raise ValueError(f"missing edit at {case}/{mode}")
            expected_mask = masks.get((case, mode), "===")
            for point, old, new in zip(POINTS, expected_mask, states, strict=True):
                counts[mode + "." + {"=": "equal", "R": "refused", "!": "different"}[new]] += 1
                if old != new:
                    kind = {"=": "accepted", "R": "lost-local", "!": "different"}[new]
                    changes.append([kind, case, mode, point, old, new])
    failed = any(c[0] not in ("accepted", "resolved") for c in changes)
    refused = any(counts[m + ".refused"] for m in MODES)
    status = "FAIL" if failed else "REVIEW" if pending or changes or refused else "CLEAN"
    return dict(status=status, counts=counts, pending=pending, changes=changes)


def run(tree, cases):
    inputs = json.dumps([(i, s) for i, s, _ in cases], ensure_ascii=False).encode()
    cmd = ["cargo", "run", "--quiet", "--offline", "--locked", "-j3",
           "-p", "plinth-preview", "--example", "markdown_gate"]
    raw = subprocess.run(cmd, cwd=tree, input=inputs, stdout=subprocess.PIPE, check=True).stdout
    return [json.loads(line) for line in raw.splitlines()]


def self_test():
    cases = [("cm1", "甲", "A"), ("cm2", "乙", "B")]
    rows = [dict(id=i, source=s, html=h, strict=h, document="===", editing="===")
            for i, s, h in cases]
    known = {("cm1", "html"): ("test", digest("old"))}
    if compare(cases, rows, known, {})["status"] != "REVIEW":
        raise ValueError("silent improvement")
    result = compare(cases, [rows[0], dict(rows[1], html="B ")], known, {})
    if [c[0] for c in result["changes"]] != ["resolved", "new"] or result["status"] != "FAIL":
        raise ValueError("offsetting changes")
    result = compare(cases, [dict(rows[0], editing="RRR"), rows[1]], {}, {})
    if result["status"] != "FAIL" or len(result["changes"]) != 3:
        raise ValueError("refusal drift")
    same = compare(cases, [dict(rows[0], document="R=="), rows[1]], {}, {("cm1", "document"): "R=="})
    if same["status"] != "REVIEW" or same["changes"]:
        raise ValueError("refused local edit treated as success")
    drift = compare(cases, [dict(rows[0], document="=R="), rows[1]], {}, {("cm1", "document"): "R=="})
    if [x[0] for x in drift["changes"]] != ["accepted", "lost-local"]:
        raise ValueError("offsetting fast path changes")
    if compare(cases, [rows[0], dict(rows[1], editing="==!")], {}, {})["status"] != "FAIL":
        raise ValueError("accepted mismatched edit")
    bare = [("gfm621", "甲 www.a.test", '<a href="http://www.a.test">www.a.test</a>')]
    sample = dict(rows[0], id=bare[0][0], source=bare[0][1], html=bare[0][2], strict=bare[0][2],
                  links=[[4, 14, "external", "http://www.a.test", "www.a.test"]])
    if (compare(bare, [sample], {}, {})["status"] != "CLEAN" or
            compare(bare, [dict(sample, links=[])], {}, {})["status"] != "FAIL"):
        raise ValueError("missing preview link escaped detection")
    for bad in ([], rows[:1], rows[::-1], [rows[0]] * 2, [dict(rows[0], source=""), rows[1]]):
        try:
            compare(cases, bad, {}, {})
        except ValueError:
            continue
        raise ValueError("accepted missing or mismatched inputs")
    print("self-test OK")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("fixture", type=Path, nargs="?")
    cli.add_argument("--sources", type=Path, nargs=2, metavar=("COMMONMARK", "GFM"),
                     help="local CommonMark 0.31.2 and GFM 0.29-gfm spec files")
    cli.add_argument("--check-drift", action="store_true",
                     help="exit 0 only when every observation matches the reviewed baseline")
    cli.add_argument("--explain", choices=IDS, metavar="ID", help="show one fixture and its actual output")
    cli.add_argument("--self-test", action="store_true")
    args = cli.parse_args()
    known, masks = baseline()
    if args.self_test:
        self_test()
        return 0
    if bool(args.fixture) == bool(args.sources):
        raise ValueError("provide either cases.json or --sources COMMONMARK GFM")
    cases = load_cases(args.fixture, args.sources)
    rows = run(Path(__file__).resolve().parents[2], cases)
    result = compare(cases, rows, known, masks)
    if args.explain:
        i = IDS.index(args.explain)
        result["example"] = dict(rows[i], expected=cases[i][2])
    print(json.dumps(result, indent=2, ensure_ascii=False))
    if args.check_drift:
        return int(bool(result["changes"]))
    return {"CLEAN": 0, "FAIL": 1, "REVIEW": 2}[result["status"]]


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        sys.exit(f"Markdown gate failed: {error}")
