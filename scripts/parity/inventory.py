#!/usr/bin/env python3
"""Turns Swift Testing's xUnit reports into the test inventory (#291).

    scripts/parity/inventory.py <out-dir> <report.xml>...

Writes `<out-dir>/<Target>.tsv` per test target, rows `<Target>/<Suite>/<test>\t<result>` sorted,
and `<out-dir>/summary.tsv` with the counts. The suite is the classname after the module, nested
suites joined with `.` (`E2E.EngineRunE2ETests`); a test outside any suite has the suite `-`. The
result is `passed`, `failed` or `skipped` (an E2E test without CRAMPET_E2E=1). A parameterised test
is one row: Swift Testing reports one testcase per function.

Python's standard library only, so it runs anywhere python3 does (Windows included).
"""

import collections
import os
import sys
import xml.etree.ElementTree as ET


def main(out, reports):
    rows = collections.defaultdict(dict)
    for report in reports:
        for case in ET.parse(report).getroot().iter("testcase"):
            target, _, suite = case.get("classname", "").partition(".")
            key = f"{target}/{suite or '-'}/{case.get('name')}"
            if case.find("failure") is not None or case.find("error") is not None:
                result = "failed"
            elif case.find("skipped") is not None:
                result = "skipped"
            else:
                result = "passed"
            # A test seen twice (it shouldn't be) keeps its worst result.
            previous = rows[target].get(key)
            if previous != "failed":
                rows[target][key] = result if previous in (None, "passed") else previous
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "summary.tsv"), "w") as summary:
        summary.write("target\ttotal\tpassed\tfailed\tskipped\n")
        for target in sorted(rows):
            counts = collections.Counter(rows[target].values())
            summary.write(
                f"{target}\t{len(rows[target])}\t{counts['passed']}\t{counts['failed']}\t"
                f"{counts['skipped']}\n")
            with open(os.path.join(out, f"{target}.tsv"), "w") as tsv:
                tsv.write("key\tresult\n")
                for key in sorted(rows[target]):
                    tsv.write(f"{key}\t{rows[target][key]}\n")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2:])
