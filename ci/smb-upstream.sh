#!/usr/bin/env bash
# Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
# licensed under the terms of the MIT license which can be found in the
# root directory of this project.
#
# Fails when crates.io has an smb-server newer than the release QS/400's
# vendored copy was last compared with: the "Compared through:" line of
# net/smb-server/QS400-PATCHES.md ("Upstream watch"). Run weekly by
# .github/workflows/smb-upstream.yml; by hand from the repository root.

set -euo pipefail

file=net/smb-server/QS400-PATCHES.md
semver='^[0-9]+\.[0-9]+\.[0-9]+$'

recorded=$(sed -n 's/^Compared through: \([0-9][0-9.]*\).*/\1/p' "$file" | head -n 1)
if ! [[ $recorded =~ $semver ]]; then
  echo "::error::$file has no 'Compared through: X.Y.Z' line"
  exit 2
fi

json=$(curl -fsSL --retry 3 --max-time 60 \
  -A "qs400-ci smb-upstream-watch" \
  https://crates.io/api/v1/crates/smb-server)
newest=$(printf '%s' "$json" | jq -r '.crate.max_stable_version // .crate.max_version')
if ! [[ $newest =~ $semver ]]; then
  echo "::error::crates.io answered no usable version for smb-server: $newest"
  exit 2
fi

highest=$(printf '%s\n%s\n' "$recorded" "$newest" | sort -V | tail -n 1)
if [ "$highest" != "$recorded" ]; then
  echo "::error::smb-server $newest is on crates.io; $file records $recorded as compared. Compare upstream's changes with the vendored copy and record it (QS400-PATCHES.md, \"Upstream watch\")."
  exit 1
fi
echo "smb-server: newest on crates.io $newest, compared through $recorded"
