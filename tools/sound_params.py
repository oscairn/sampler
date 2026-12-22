# SPDX-License-Identifier: AGPL-3.0-or-later
"""The parameters a sound carries, read from the engine's own lists (crates/sample-voice/src/params.rs)."""
import os
import re


def sound_params():
    """(element, part): each [(id, default)] in the list's order, which is the binary form's."""
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'crates', 'sample-voice', 'src', 'params.rs')
    with open(path, encoding='utf-8') as f:
        _, element, part = f.read().split('\nparams! {\n')
    row = re.compile(r'^    \w+ "(\w+)" -?\d+, -?\d+, (-?\d+);', re.M)
    return tuple([(pid, int(default)) for pid, default in row.findall(text)] for text in (element, part))
