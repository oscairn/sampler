#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Check the built .clap's exported symbol list: it must export only clap_entry.

    check_exports.py <file.clap>

Linux (nm -D): every defined dynamic symbol (T/D/B/R/S, and the weak/unique
W/V/u) must be clap_entry; undefined imports (U) are ignored. macOS (nm -g):
the only external, text/data symbol must be _clap_entry.

Exits non-zero naming every unexpected exported symbol.
"""
import subprocess
import sys


def defined_symbols(line):
    # nm -D: "<addr> <type> <name>" or "         w <name>" for undefined weak.
    parts = line.split()
    if len(parts) != 3:
        return None
    return parts[1], parts[2]


def check_linux(path):
    out = subprocess.run(['nm', '-D', path], capture_output=True, text=True, check=True).stdout
    exported = []
    for line in out.splitlines():
        d = defined_symbols(line)
        if d is None:
            continue
        kind, name = d
        # A defined symbol has a non-empty address field; undefined imports are "U".
        if kind in ('T', 'D', 'B', 'R', 'S', 'W', 'V', 'u'):
            exported.append(name)
    problems = [f'unexpected exported symbol: {n}' for n in exported if n != 'clap_entry']
    if 'clap_entry' not in exported:
        problems.append('clap_entry is not exported')
    return problems


def check_macos(path):
    out = subprocess.run(['nm', '-g', path], capture_output=True, text=True, check=True).stdout
    exported = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) != 3:
            continue
        kind, name = parts[1], parts[2]
        if kind in ('T', 'D', 'S'):
            exported.append(name)
    problems = [f'unexpected exported symbol: {n}' for n in exported if n != '_clap_entry']
    if '_clap_entry' not in exported:
        problems.append('_clap_entry is not exported')
    return problems


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: check_exports.py <file.clap>')
    path = sys.argv[1]
    if sys.platform == 'darwin':
        problems = check_macos(path)
    else:
        problems = check_linux(path)
    if problems:
        for p in problems:
            print(f'check_exports: {p}', file=sys.stderr)
        sys.exit(1)
    print(f'check_exports: {path} exports only clap_entry')


if __name__ == '__main__':
    main()