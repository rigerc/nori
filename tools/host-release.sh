#!/usr/bin/env bash
# The same desktop/CLI builders run locally, in Docker, and on CI workers.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
python3 -c 'import sys; sys.exit(sys.version_info < (3, 10))' || { echo "the release builders need Python 3.10+" >&2; exit 1; }
exec python3 "$root/tools/host-release/build.py" "$@"
