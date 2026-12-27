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
# MarkText publishes a distinct historical fixture under a similar version label.
# Never map an observation from one edition by its example number alone.
FINGERPRINTS = {
    "ab12820612e206145c36aa9ae5bbc6cd04192fd6ad384e36aae65154c81108bc": "gfm",
    "9847bd8314aa8f4dfa9fdaf4f5e8a127a35dfe44353d9122fe5254a910cfde48": "marktext",
}
LENGTHS = {"commonmark": 652, "gfm": 677, "marktext": 672}
AUTO = {"commonmark": (), "gfm": range(622, 636), "marktext": range(621, 632)}
REASONS = frozenset("""
    auto-email auto-enabled auto-export auto-ftp auto-protocol auto-suffix comment
    dialect-strong empty-tbody gfm-tagfilter intertag-ws latex subscript table-align
    task-spacing text-quote wiki
""".split())
MODES = ("document", "editing")
POINTS = ("first", "end", "tail")


def ids(section):
    prefix = "cm" if section == "commonmark" else "gfm"
    return [prefix + str(i) for i in range(1, LENGTHS[section] + 1)]


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate field {key}")
        result[key] = value
    return result


def digest(value):
    if not isinstance(value, str):
        value = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(value.encode()).hexdigest()


def examples(path):
    """Read local spec examples. Reject any variation after normalization."""
    text = path.read_text(encoding="utf-8")
    if text.lstrip().startswith("["):
        for number, example in enumerate(json.loads(text, object_pairs_hook=unique), 1):
            if not isinstance(example, dict):
                raise ValueError("invalid spec entry")
            if int(example.get("example", number)) != number:
                raise ValueError(f"bad example number at {number}")
            yield example["markdown"], example["html"]
    elif '<div class="example" id="example-1">' in text:
        # The published GFM page is an offline input. Only read its spec pairs.
        pattern = (r'<div class="example" id="example-(\d+)">.*?'
                   r'<pre><code class="language-markdown">(.*?)</code></pre>.*?'
                   r'<pre><code class="language-html">(.*?)</code></pre>')

        def decode(s):
            return html.unescape(s.replace('<span class="space"> </span>', ' '))

        for number, (n, md, expected) in enumerate(re.findall(pattern, text, re.S), 1):
            if number != int(n):
                raise ValueError(f"bad GFM example number at {number}")
            yield decode(md), decode(expected)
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
                for r in json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)]
    cases = [(i, md.replace("→", "\t"), h.replace("→", "\t")) for i, md, h in rows]
    edition = FINGERPRINTS.get(digest(cases))
    if not edition or [r[0] for r in cases] != ids("commonmark") + ids(edition):
        raise ValueError("missing, reordered or changed CommonMark/GFM fixtures")
    return edition, cases


def section_baseline(section, data):
    if set(data) != {"differences", "refusals"}:
        raise ValueError(f"invalid baseline section {section}")
    cases_in_section = set(ids(section))
    autolinks = {f"gfm{i}" for i in AUTO[section]}
    known, edits = {}, {}
    for key, (reason, sha) in data["differences"].items():
        case, profile = key.split("/")
        if case not in cases_in_section or reason not in REASONS or not re.fullmatch("[0-9a-f]{64}", sha):
            raise ValueError(key)
        for name in profile.split(","):
            if name == "preview" and case not in autolinks:
                raise ValueError(key)
            if name not in ("html", "strict", "preview") or (case, name) in known:
                raise ValueError(key)
            known[case, name] = (reason, sha)
    for key, cases in data["refusals"].items():
        modes, mask = key.split("/")
        if not re.fullmatch("[=R]{3}", mask) or mask == "===" or not cases:
            raise ValueError(key)
        for mode in modes.split(","):
            for case in cases:
                if case not in cases_in_section or mode not in MODES or (case, mode) in edits:
                    raise ValueError((case, mode))
                edits[case, mode] = mask
    return known, edits


def baseline():
    data = json.loads(BASE.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if set(data) != set(LENGTHS):
        raise ValueError("incorrect corpus sections")
    return {section: section_baseline(section, values) for section, values in data.items()}


def expected_links(source, expected):
    # These pinned GFM examples contain only plain-text anchors.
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


def compare(cases, rows, known, masks, autolinks=()):
    changes, pending = [], Counter()
    suites = {"cm": Counter(), "gfm": Counter()}
    for (case, source, expected), row in zip(cases, rows, strict=True):
        counts = suites["cm" if case.startswith("cm") else "gfm"]
        if row["id"] != case or row["source"] != source:
            raise ValueError(f"wrong ID or source at {case}")
        goals = {"html": expected, "strict": expected}
        if case in autolinks:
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
    counts = suites["cm"] + suites["gfm"]
    refused = any(counts[m + ".refused"] for m in MODES)
    status = "FAIL" if failed else "REVIEW" if pending or changes or refused else "CLEAN"
    return dict(status=status, counts=counts, per_spec=suites, pending=pending, changes=changes)


def report(edition, cases, rows, baselines, i=None):
    # Aggregate counts and a single-case explanation must use the same baselines.
    cm, cm_masks = baselines["commonmark"]
    gfm, gfm_masks = baselines[edition]
    known, masks = cm | gfm, cm_masks | gfm_masks
    links = {f"gfm{n}" for n in AUTO[edition]}
    result = compare(cases, rows, known, masks, links)
    result.update(edition=edition, examples=len(cases), fingerprint=digest(cases))
    if i is not None:
        case, source, expected = cases[i]
        example = result["example"] = dict(rows[i], expected=expected)
        example["reviewed"] = {mode: reason for (key, mode), (reason, _) in known.items() if key == case}
        example["expected_local"] = {mode: masks.get((case, mode), "===") for mode in MODES}
        if case in links:
            example["expected_links"] = expected_links(source, expected)
    return result


def run(tree, cases):
    inputs = json.dumps([(i, s) for i, s, _ in cases], ensure_ascii=False).encode()
    cmd = ["cargo", "run", "--quiet", "--offline", "--locked", "-j3",
           "-p", "plinth-preview", "--example", "markdown_gate"]
    raw = subprocess.run(cmd, cwd=tree, input=inputs, stdout=subprocess.PIPE, check=True).stdout
    return [json.loads(line, object_pairs_hook=unique) for line in raw.splitlines()]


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
    if (compare(bare, [sample], {}, {}, {"gfm621"})["status"] != "CLEAN" or
            compare(bare, [dict(sample, links=[])], {}, {}, {"gfm621"})["status"] != "FAIL"):
        raise ValueError("missing preview link escaped detection")
    for bad in ([], rows[:1], rows[::-1], [rows[0]] * 2, [dict(rows[0], source=""), rows[1]]):
        try:
            compare(cases, bad, {}, {})
        except ValueError:
            continue
        raise ValueError("accepted missing or mismatched inputs")
    malformed = [
        lambda: json.loads('{"cm1": 1, "cm1": 2}', object_pairs_hook=unique),
        lambda: section_baseline("gfm", {"differences": {"cm1/html": ["wiki", digest("x")]}, "refusals": {}}),
        lambda: section_baseline("marktext", {"differences": {"gfm635/preview": ["wiki", digest("x")]}, "refusals": {}}),
        lambda: section_baseline("commonmark", {"differences": {}, "refusals": {"editing/!==": ["cm1"]}}),
    ]
    for check in malformed:
        try:
            check()
        except ValueError:
            continue
        raise ValueError("accepted a malformed or mismatched baseline")
    for edition in ("marktext", "gfm"):
        masks = {("cm1", "editing"): "==R"}
        ref = {"commonmark": (known, masks), edition: ({}, {})}
        actual = [dict(rows[0], html="old", editing="==R"), rows[1]]
        result = report(edition, cases, actual, ref, 0)
        sample = result["example"]
        if (result["changes"] or sample["reviewed"] != {"html": "test"} or
                sample["expected_local"] != {"editing": "==R", "document": "==="}):
            raise ValueError("CommonMark baseline missing from the case explanation")
    print("self-test OK")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("fixture", type=Path, nargs="?")
    cli.add_argument("--sources", type=Path, nargs=2, metavar=("COMMONMARK", "GFM"),
                     help="local CommonMark 0.31.2 and GFM HTML or MarkText fixture JSON")
    cli.add_argument("--check-drift", action="store_true",
                     help="exit 0 only when every observation matches the reviewed baseline")
    cli.add_argument("--explain", metavar="ID", help="show one fixture and its actual output")
    cli.add_argument("--self-test", action="store_true")
    args = cli.parse_args()
    baselines = baseline()
    if args.self_test:
        if args.fixture or args.sources or args.explain or args.check_drift:
            raise ValueError("--self-test does not run the corpus, use it alone")
        self_test()
        return 0
    if bool(args.fixture) == bool(args.sources):
        raise ValueError("provide either cases.json or --sources COMMONMARK GFM")
    edition, cases = load_cases(args.fixture, args.sources)
    i = None
    if args.explain:
        names = ids("commonmark") + ids(edition)
        if args.explain not in names:
            raise ValueError(f"{args.explain} is not in {edition} (cm1..cm652, gfm1..gfm{LENGTHS[edition]})")
        i = names.index(args.explain)
    rows = run(Path(__file__).resolve().parents[2], cases)
    result = report(edition, cases, rows, baselines, i)
    print(json.dumps(result, indent=2, ensure_ascii=False))
    if args.check_drift:
        return int(bool(result["changes"]))
    return {"CLEAN": 0, "FAIL": 1, "REVIEW": 2}[result["status"]]


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.CalledProcessError) as error:
        sys.exit(f"Markdown gate failed: {error}")
