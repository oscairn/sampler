#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Shared plumbing for the release scripts: read release.conf / model conf, hash files, validate model JSONs."""
import hashlib
import json
import math
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, '..', '..'))

MODEL_FORMAT = 'org.oscairn.sampler.model'
MODEL_SUFFIX = '.osampler-model'
MODEL_DOC = 'model.json'
MODEL_VERSION = 1
MODEL_MAX_BYTES = 1 << 20
MODEL_ID_RE = re.compile(r'^[A-Za-z0-9._-]{1,64}$')
MODEL_INFO_FIELDS = {
    'id', 'name', 'description', 'tags', 'color', 'revision', 'parent', 'hash', 'origin',
}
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
MODEL_ALLOWED_FIELDS = {'format', 'version', 'info', 'polarity'} | set(MODEL_NUMBER_FIELDS)


def conf(path=None):
    """Parse a release conf's KEY=VALUE lines (the same file the sh scripts source)."""
    target = os.path.join(HERE, 'release.conf') if path is None else (
        path if os.path.isabs(path) else os.path.join(REPO, path))
    out = {}
    with open(target, encoding='utf-8') as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith('#'):
                continue
            key, _, value = line.partition('=')
            out[key] = value.strip().strip('"')
    return out


def sha256(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


def check_model_bytes(raw_bytes, label):
    """Validate one org.oscairn.sampler.model v1 JSON document (RFC 0052); return error string or None."""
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
    if obj.get('format') != MODEL_FORMAT:
        return f'{label}: format is {obj.get("format")!r}, expected {MODEL_FORMAT!r}'
    ver = obj.get('version')
    if not isinstance(ver, int) or isinstance(ver, bool) or ver != MODEL_VERSION:
        return f'{label}: version is {ver!r}, expected {MODEL_VERSION}'
    info = obj.get('info')
    if not isinstance(info, dict):
        return f'{label}: missing info object'
    for key in info:
        if key not in MODEL_INFO_FIELDS:
            return f'{label}: unknown field info.{key}'
    mid = info.get('id')
    if not isinstance(mid, str) or not MODEL_ID_RE.fullmatch(mid):
        return f'{label}: invalid info.id {mid!r}'
    name = info.get('name')
    if not isinstance(name, str) or not (1 <= len(name.encode('utf-8')) <= 256) or any(ord(c) < 0x20 or ord(c) == 0x7f for c in name):
        return f'{label}: invalid info.name {name!r}'
    if 'polarity' in obj and obj['polarity'] not in ('normal', 'inverted'):
        return f'{label}: polarity is {obj["polarity"]!r}, expected "normal" or "inverted"'
    for key, (lo, hi) in MODEL_NUMBER_FIELDS.items():
        if key not in obj:
            continue
        v = obj[key]
        if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or not (lo <= v <= hi):
            return f'{label}: {key} is {v!r}: {lo} to {hi}'
    return None
