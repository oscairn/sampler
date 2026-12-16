#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Shared plumbing for the release scripts: read release.conf, hash files."""
import hashlib
import json
import math
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, '..', '..'))


def conf():
    """Parse release.conf's KEY=VALUE lines (the same file the sh scripts source)."""
    out = {}
    with open(os.path.join(HERE, 'release.conf'), encoding='utf-8') as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith('#'):
                continue
            key, _, value = line.partition('=')
            out[key] = value.strip().strip('"')
    return out


def asset_parts(c=None):
    """Parse ASSET_PARTS: semicolon-separated '<id> <version> <folder> [name]' entries."""
    c = conf() if c is None else c
    raw = c.get('ASSET_PARTS', '').strip()
    if not raw:
        return []
    out = []
    for entry in raw.split(';'):
        entry = entry.strip()
        if not entry:
            continue
        parts = entry.split(None, 3)
        if len(parts) < 3:
            raise SystemExit(f'release_conf: ASSET_PARTS entry {entry!r} must be "<id> <version> <folder> [name]"')
        asset_id, version, folder = parts[0], parts[1], parts[2]
        name = parts[3] if len(parts) == 4 else f"{c['PACKAGE_NAME']} {folder.lower()}"
        out.append({'id': asset_id, 'version': version, 'folder': folder, 'name': name,
                    'file': f'{asset_id}-{version}.zip'})
    return out


def sha256(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


MODEL_KIND = 'org.oscairn.sampler/model'
MODEL_VERSION = 1
MODEL_MAX_BYTES = 1 << 20
MODEL_ID_RE = re.compile(r'^[A-Za-z0-9._-]{1,128}$')
MODEL_NUMBER_FIELDS = {
    'output_gain_db': (-24.0, 24.0),
    'thru_element_db': (-24.0, 0.0),
    'amp_floor_db': (-120.0, -40.0),
    'release_end_db': (-120.0, -40.0),
    'single_retrigger_seconds_per_60db': (0.001, 1.0),
    'attack_scale': (0.1, 10.0),
    'decay_scale': (0.1, 10.0),
    'release_scale': (0.1, 10.0),
    'filter_top_hz': (1000.0, 9000.0),
    'cutoff_offset_cents': (-2400.0, 2400.0),
    'resonance_scale': (0.25, 4.0),
    'elfo_hz': (0.1, 50.0),
    'part_lfo_lag_seconds': (0.0, 0.5),
    'glide_tick_seconds': (0.001, 0.1),
}
MODEL_ALLOWED_FIELDS = {'kind', 'version', 'id', 'name', 'notes', 'polarity'} | set(MODEL_NUMBER_FIELDS)


def validate_model_json(raw_bytes, label):
    """Validate one org.oscairn.sampler/model JSON document; return error string or None."""
    if len(raw_bytes) > MODEL_MAX_BYTES:
        return f'{label}: larger than {MODEL_MAX_BYTES} bytes'
    try:
        obj = json.loads(raw_bytes.decode('utf-8'))
    except (UnicodeDecodeError, ValueError) as e:
        return f'{label}: not valid JSON: {e}'
    if not isinstance(obj, dict):
        return f'{label}: not a JSON object'
    for key in obj:
        if key not in MODEL_ALLOWED_FIELDS:
            return f'{label}: unknown field {key!r}'
    if obj.get('kind') != MODEL_KIND:
        return f'{label}: kind is {obj.get("kind")!r}, expected {MODEL_KIND!r}'
    ver = obj.get('version')
    if not isinstance(ver, int) or isinstance(ver, bool) or ver != MODEL_VERSION:
        return f'{label}: version is {ver!r}, expected {MODEL_VERSION}'
    mid = obj.get('id')
    if not isinstance(mid, str) or not MODEL_ID_RE.fullmatch(mid):
        return f'{label}: invalid id {mid!r}'
    name = obj.get('name')
    if not isinstance(name, str) or not (1 <= len(name.encode('utf-8')) <= 64) or any(ord(c) < 0x20 or ord(c) == 0x7f for c in name):
        return f'{label}: invalid name {name!r}'
    if 'notes' in obj:
        notes = obj['notes']
        if not isinstance(notes, str) or not (1 <= len(notes.encode('utf-8')) <= 4096):
            return f'{label}: invalid notes'
    if 'polarity' in obj and obj['polarity'] not in ('normal', 'inverted'):
        return f'{label}: polarity is {obj["polarity"]!r}, expected "normal" or "inverted"'
    for key, (lo, hi) in MODEL_NUMBER_FIELDS.items():
        if key not in obj:
            continue
        v = obj[key]
        if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or not (lo <= v <= hi):
            return f'{label}: {key} is {v!r}: {lo} to {hi}'
    return None
