#!/bin/sh
set -eu
exec python3 -B "$(dirname "$0")/../extensions/rezero-web-novel/build.py" "$@"
