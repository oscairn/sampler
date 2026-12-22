#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""The plugin's descriptor and build facts, read from its source (no duplicated constant).

The version is the plugin crate's (PLUGIN_VERSION_FILE in release.conf), the id, name and CLAP version are constants
in PLUGIN_SOURCE_FILE. Used by manifest.py (to cross-check the tag) and by the release workflow (a dry run has no tag,
so it must derive one).
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from release_conf import REPO, conf


def find(key, pattern):
    """The groups of `pattern` in the file release.conf's `key` names."""
    path = conf()[key]
    with open(os.path.join(REPO, path), encoding='utf-8') as f:
        m = re.search(pattern, f.read(), re.M)
    if not m:
        sys.exit(f'version.py: no match for {pattern} in {path}')
    return m.groups()


def descriptor():
    return {'version': find('PLUGIN_VERSION_FILE', r'^version = "([^"]*)"')[0],
            'id': find('PLUGIN_SOURCE_FILE', r'\bPLUGIN_ID: &CStr = c"([^"]*)"')[0],
            'name': find('PLUGIN_SOURCE_FILE', r'\bPLUGIN_NAME: &CStr = c"([^"]*)"')[0]}


def clap_version():
    return '.'.join(find('PLUGIN_SOURCE_FILE', r'clap_version \{ major: (\d+), minor: (\d+), revision: (\d+) \}'))


def oscairn_clap_commit():
    return find('PLUGIN_VERSION_FILE', r'oscairn-clap", rev = "([0-9a-f]{40})"')[0]


if __name__ == '__main__':
    print(descriptor()['version'])
