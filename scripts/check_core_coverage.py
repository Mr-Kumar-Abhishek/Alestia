#!/usr/bin/env python3
"""Parse an LCOV report (`lcov.info`) and enforce per-crate line coverage floors for core crates."""
import pathlib
import sys

CORE_CRATES = [
    ("alestia-util", 90.0),
    ("alestia-math", 90.0),
    ("alestia-astro", 90.0),
    ("alestia-ephem", 90.0),
]


def parse_lcov(path: pathlib.Path) -> dict[str, tuple[int, int]]:
    totals: dict[str, list[int]] = {}
    current_crate: str | None = None
    for raw in path.read_text(encoding="utf-8").splitlines():
        if raw.startswith("SF:"):
            sf = raw[3:].replace("\\", "/")
            current_crate = None
            for crate, _ in CORE_CRATES:
                marker = f"crates/{crate}/src/"
                if marker in sf:
                    current_crate = crate
                    totals.setdefault(crate, [0, 0])
                    break
        elif current_crate is not None and raw.startswith("DA:"):
            parts = raw[3:].split(",")
            if len(parts) >= 2:
                hits = int(parts[1])
                totals[current_crate][0] += 1
                if hits > 0:
                    totals[current_crate][1] += 1
    return {k: (v[0], v[1]) for k, v in totals.items()}


def main() -> int:
    lcov_path = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "lcov.info")
    if not lcov_path.is_file():
        print(f"error: LCOV file not found: {lcov_path}", file=sys.stderr)
        return 1

    totals = parse_lcov(lcov_path)
    failed = False
    print("Core crate line coverage report (from lcov.info):")
    for crate, floor in CORE_CRATES:
        found, hit = totals.get(crate, (0, 0))
        pct = (100.0 * hit / found) if found > 0 else 0.0
        status = "PASS" if pct >= floor else "FAIL"
        print(f"  {crate:15s}: {hit:5d}/{found:5d} ({pct:6.2f}%)  [floor >= {floor:.1f}%]  {status}")
        if pct < floor:
            failed = True

    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
