#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The locked footprint of a large pack (Linux; the acceptance check for reading packs without mapping them).
#   sh tools/mlock/footprint.sh SRC WORK [N]
# SRC the source tree, WORK a scratch folder with room for the build and about 2 x N x 11 MB; N noise files of 60 s (default 40: a pack of about 450 MB).
# Run where mlockall may lock that much, for example `docker run --ulimit memlock=-1 ...`.
set -eu
SRC=$1; WORK=$2; N=${3:-40}
mkdir -p "$WORK/wav"
cd "$SRC"
cargo build --locked --release -p oscairn-sample-io --example footprint --target-dir "$WORK/target"
(cd third_party/samplepack && cargo build --locked --release -p samplepack-cli --target-dir "$WORK/target")
FOOTPRINT=$WORK/target/release/examples/footprint
[ -f "$WORK/big.osp" ] || { "$FOOTPRINT" gen "$WORK/wav" "$N"; "$WORK/target/release/samplepack" pack -o "$WORK/big.osp" "$WORK"/wav/*.wav > /dev/null; rm -rf "$WORK/wav"; }
ls -l "$WORK/big.osp"
"$FOOTPRINT" measure "$WORK/big.osp"
