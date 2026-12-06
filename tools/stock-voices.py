#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Measure what the stock library needs of the core's fixed sizes (issue #25).

    stock-voices.py LIBRARY OUTDIR

LIBRARY is a converted library folder (its Sounds/ holds <sound>.osound/nodes/node-N/state/state.clap
nodes). Every node whose state is an `oscairn-sampler-contexts/3` snapshot is read: the sound's blob
(the base64 after the last space of the state's second line) is parsed as the sound format's binary
form (core/pcore.h, core/sound.cpp), and for each sound the script reports

  * the largest number of regions one note starts (elements x layers): the maximum, over every key and
    velocity, of the regions whose key and velocity ranges contain it (a key-off element's regions do
    not start on a note; element selection can only lower the count, so this is an upper bound), and
  * the element voices of one plan a held 10-finger chord plus a sustained pedal of 32 notes needs:
    that many regions (42 notes) of the sound's most demanding plan. A plan is (channels, filter); the
    blob does not name a sample's channels, so the regions are grouped by their element's filter type
    (the filter types the core builds; type 18 and the types it does not build are thru, core/pcore.h).

It prints the distribution (median, 95th percentile, maximum, the sounds at the maximum), writes the
20 most demanding sounds as sound texts (the format tools/pcbench.cpp renders) and a list of them, and
writes the dense event list (a 32-note sustained pedal run plus repeated chords) pcbench plays.
"""
import base64
import os
import struct
import sys

# The element and part parameter ids and defaults, from the core's tables (core/params.inc,
# core/partparams.inc): X(enum, id, low, high, default).
def load_params(path):
    params = []
    for line in open(path):
        line = line.strip()
        if not line.startswith('X('):
            continue
        body = line[2:line.rindex(')')]
        parts = [p.strip() for p in body.split(',')]
        params.append((parts[1].strip('"'), int(parts[4].split(')')[0].split('/')[0])))
    return params


ELEMENT = load_params(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'core', 'params.inc'))
PART = load_params(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'core', 'partparams.inc'))
ELEMENT_ID = {name: i for i, (name, _) in enumerate(ELEMENT)}
PART_ID = {name: i for i, (name, _) in enumerate(PART)}
EL_DEFAULT = [d for _, d in ELEMENT]
PART_DEFAULT = [d for _, d in PART]

# The region record in the blob (core/sound.cpp's writeBlob): 5 bytes (lo key, hi key, lo velocity, hi
# velocity, root), a transpose byte, a loop byte, an element byte, a sample index, a tune, a level, a pan,
# a loop start and end, and the sample's start and end.
REGION = struct.Struct('<5BbBBHHiihHII')


class Sound:
    def __init__(self, path, name, blob):
        self.path, self.name = path, name
        b = blob[16:]
        o = 0
        nref, nel, nreg, npart = struct.unpack_from('<4H', b, o)
        o += 8
        part = struct.unpack_from('<%dh' % npart, b, o)
        o += 2 * npart
        self.part = {PART[i][0]: v for i, v in enumerate(part) if i < len(PART)}
        self.ref = []
        for _ in range(nref):
            n = b[o]
            self.ref.append(b[o + 1:o + 1 + n].decode())
            o += 1 + n
        self.element = []
        for _ in range(nel):
            n, = struct.unpack_from('<H', b, o)
            o += 2
            vals = {}
            for k in range(n):
                i, x = struct.unpack_from('<Hh', b, o + 4 * k)
                vals[i] = x
            o += 4 * n
            v = list(EL_DEFAULT)
            for i, x in vals.items():
                if i < len(v):
                    v[i] = x
            self.element.append(v)
        self.region = []
        for _ in range(nreg):
            f = REGION.unpack_from(b, o)
            o += REGION.size
            self.region.append({'lo': f[0], 'hi': f[1], 'loVel': f[2], 'hiVel': f[3], 'root': f[4],
                                'element': f[8], 'sample': f[9], 'tune': f[10], 'level': f[11], 'pan': f[12],
                                'loop': (f[14], f[15]) if f[6] else None})
        nw, = struct.unpack_from('<H', b, o)
        o += 2
        self.waveform = [b[o + 32 * k:o + 32 * k + 32].hex() for k in range(nw)]

    def text(self):
        """The sound in the text form (core/sound.cpp's readText)."""
        out = ['oscairn-sampler-sound/1']
        part = ['%s=%d' % (name, value) for name, value in self.part.items() if value != PART_DEFAULT[PART_ID[name]]]
        if part:
            out.append('part ' + ' '.join(part))
        for ref in self.ref:
            out.append('sample ' + ref)
        for e in self.element:
            values = ['%s=%d' % (ELEMENT[i][0], v) for i, v in enumerate(e) if v != EL_DEFAULT[i]]
            out.append('element' + (' ' + ' '.join(values) if values else ''))
        for w in self.waveform:
            out.append('waveform ' + w)
        for r in self.region:
            line = 'region key=%d-%d vel=%d-%d root=%d element=%d sample=%d' % (
                r['lo'], r['hi'], r['loVel'], r['hiVel'], r['root'], r['element'], r['sample'])
            if r['tune']:
                line += ' tune=%.2f' % (r['tune'] / 100.0)
            if r['level']:
                line += ' level=%.2f' % (r['level'] / 100.0)
            if r['pan']:
                line += ' pan=%.2f' % (r['pan'] / 100.0)
            if r['loop']:
                line += ' loop=%d-%d' % r['loop']
            out.append(line)
        return '\n'.join(out) + '\n'

    def layers(self):
        """The most regions one note starts, and the same per filter type (a plan's filter)."""
        def sweep(regions):
            best = 0
            for key in range(128):
                events = [0] * 130
                for r in regions:
                    if r['lo'] <= key <= r['hi']:
                        events[r['loVel']] += 1
                        events[r['hiVel'] + 1] -= 1
                n = 0
                for vel in range(1, 128):
                    n += events[vel]
                    best = max(best, n)
            return best

        regions = [r for r in self.region if self.element[r['element']][ELEMENT_ID['xa_control']] != 2]
        per_filter = {}
        for r in regions:
            per_filter.setdefault(self.element[r['element']][ELEMENT_ID['fil_type']], []).append(r)
        return sweep(regions), {f: sweep(rs) for f, rs in per_filter.items()}


def percentile(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(round(p * (len(values) - 1))))]


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    library, outdir = sys.argv[1], sys.argv[2]
    os.makedirs(outdir, exist_ok=True)
    sounds = []
    skipped = 0
    for root, dirs, files in os.walk(os.path.join(library, 'Sounds')):
        if 'state.clap' not in files:
            continue
        path = os.path.join(root, 'state.clap')
        with open(path, 'rb') as f:
            lines = f.read().split(b'\n')
        if not lines or not lines[0].startswith(b'oscairn-sampler-contexts/'):
            skipped += 1
            continue
        try:
            blob = base64.b64decode(lines[1].rsplit(b' ', 1)[1])
        except (IndexError, ValueError):
            skipped += 1
            continue
        if blob[:4] != b'OSMP':
            skipped += 1
            continue
        name = os.path.basename(os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(path)))))
        sounds.append(Sound(path, name, blob))
    print('library %s' % library)
    print('sounds %d (sampler contexts; %d other nodes skipped)' % (len(sounds), skipped))
    if not sounds:
        return 1
    layers = []
    plans = []
    for s in sounds:
        n, per_filter = s.layers()
        layers.append(n)
        plans.append((n, max(per_filter.values()) if per_filter else 0, s))
    for label, values in (('regions one note starts', layers),
                          ('element voices of one plan 42 notes need', [42 * p for _, p, _ in plans])):
        print('%s: median %d p95 %d max %d' % (label, percentile(values, 0.5), percentile(values, 0.95), max(values)))
        for n, p, s in sorted(plans, key=lambda x: -x[1])[:5]:
            if label.startswith('regions') and n != max(values):
                continue
            if label.startswith('element') and 42 * p != max(values):
                continue
            print('  at max: %s (%s): %d' % (s.name, s.path, n if label.startswith('regions') else 42 * p))
    top = sorted(plans, key=lambda x: (-x[1], x[2].path))[:20]
    with open(os.path.join(outdir, 'list.txt'), 'w') as f:
        for i, (_, _, s) in enumerate(top):
            name = os.path.join(outdir, '%02d.txt' % i)
            with open(name, 'w') as g:
                g.write(s.text())
            f.write(name + '\n')
    with open(os.path.join(outdir, 'events.txt'), 'w') as f:
        # a 32-note sustained pedal run (the pedal down, 32 notes held over the whole key range) plus
        # repeated 10-note chords (the same range), so every sound's key banks are played
        f.write('cc@0.000:64:127\n')
        for i in range(32):
            f.write('on@%.3f:%d:%d\n' % (0.010 * i, 4 * i, 100))
        for c in range(16):
            t = 0.500 * (c + 1)
            for k in range(10):
                f.write('on@%.3f:%d:%d\n' % (t + 0.005 * k, 24 + 8 * k, 110))
            for k in range(10):
                f.write('off@%.3f:%d\n' % (t + 0.400, 24 + 8 * k))
        f.write('cc@8.000:64:0\n')
    print('wrote %d sounds, a list and the dense event list to %s' % (len(top), outdir))
    return 0


if __name__ == '__main__':
    sys.exit(main())