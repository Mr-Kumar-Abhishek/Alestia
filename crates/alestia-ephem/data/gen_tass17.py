#!/usr/bin/env python3
"""Convert Celestia's TASS 1.7 Saturnian moon C++ tables into `tass17.bin`.

Usage: python3 gen_tass17.py <path/to/tass17.cpp> [output.bin]

Binary layout (all little-endian):
  8-byte magic: b"TASS17\\x00\\x01"
  for each moon in MOONS (8: Mimas, Enceladus, Tethys, Dione, Rhea, Titan, Hyperion, Iapetus):
    u32 term_count (0 for Hyperion)
    term_count * 8 signed bytes (i8 integer combinations)
    u32 apf_count
    apf_count * (f64 ampl, f64 phas, f64 freq)
"""
import re
import struct
import sys

MAGIC = b"TASS17\x00\x01"

MOONS = [
    ("Mimas", True),
    ("Enceladus", True),
    ("Tethys", True),
    ("Dione", True),
    ("Rhea", True),
    ("Titan", True),
    ("Hyperion", False),
    ("Iapetus", True),
]

TERM_BLOCK = re.compile(
    r"constexpr\s+std::array<TASSTerm,\s*(\d+)>\s+(\w+)Terms\s*\{(.*?)\};", re.S
)
TERM_ITEM = re.compile(r"TASSTerm\s*\{\s*([^}]+?)\s*\}")

APF_BLOCK = re.compile(
    r"constexpr\s+std::array<TASSAPF,\s*(\d+)>\s+(\w+)APF\s*\{(.*?)\};", re.S
)
APF_ITEM = re.compile(r"TASSAPF\s*\{\s*([^,]+),\s*([^,]+),\s*([^}]+?)\s*\}")


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit("Usage: gen_tass17.py <path/to/tass17.cpp> [output.bin]")

    src = open(sys.argv[1], encoding="utf-8").read()
    out_path = sys.argv[2] if len(sys.argv) > 2 else "tass17.bin"

    term_tables = {}
    for count_s, name, body in TERM_BLOCK.findall(src):
        rows = []
        for raw in TERM_ITEM.findall(body):
            vals = [int(v.strip()) for v in raw.split(",")]
            assert len(vals) == 8, (name, vals)
            for v in vals:
                assert -128 <= v <= 127, (name, v)
            rows.append(tuple(vals))
        assert len(rows) == int(count_s), (name, len(rows), count_s)
        term_tables[name] = rows

    apf_tables = {}
    for count_s, name, body in APF_BLOCK.findall(src):
        rows = []
        for a, p, f in APF_ITEM.findall(body):
            rows.append((float(a.strip()), float(p.strip()), float(f.strip())))
        assert len(rows) == int(count_s), (name, len(rows), count_s)
        apf_tables[name] = rows

    out = bytearray(MAGIC)
    total_terms = 0
    total_apf = 0
    for moon, has_terms in MOONS:
        terms = term_tables[moon] if has_terms else []
        apf = apf_tables[moon]
        out += struct.pack("<I", len(terms))
        for row in terms:
            out += struct.pack("<8b", *row)
        out += struct.pack("<I", len(apf))
        for row in apf:
            out += struct.pack("<ddd", *row)
        total_terms += len(terms)
        total_apf += len(apf)
        print(f"  {moon:10s}: {len(terms):4d} terms, {len(apf):4d} APF")

    with open(out_path, "wb") as handle:
        handle.write(out)
    print(
        f"wrote {out_path}: {len(out)} bytes, {total_terms} term rows, {total_apf} APF rows"
    )


if __name__ == "__main__":
    main()
