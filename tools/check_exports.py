#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Check the built .clap's exported symbol list: it must export only clap_entry.

    check_exports.py <file.clap>

Every defined external symbol counts (nm -D --defined-only on Linux, nm -gU on macOS),
weak and unique ones included. Exits non-zero naming every unexpected one.
"""
import subprocess
import sys


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: check_exports.py <file.clap>')
    path = sys.argv[1]
    mac = sys.platform == 'darwin'
    cmd = ['nm', '-gU', path] if mac else ['nm', '-D', '--defined-only', path]
    out = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
    names = [line.split()[-1] for line in out.splitlines() if line.strip()]
    want = '_clap_entry' if mac else 'clap_entry'
    problems = [f'unexpected exported symbol: {n}' for n in names if n != want]
    if want not in names:
        problems.append(f'{want} is not exported')
    for p in problems:
        print(f'check_exports: {p}', file=sys.stderr)
    if problems:
        sys.exit(1)
    print(f'check_exports: {path} exports only clap_entry')


if __name__ == '__main__':
    main()
