#!/bin/sh
# The paid agent benchmark on Debian 13 and Windows 11: see README.md. Needs macOS's own Python (Apple's command line tools).
here="$(cd "$(dirname "$0")" && pwd)"
PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.local/share/winfer-os/lima/bin"
exec /usr/bin/python3 -B "$here/agents.py" "$@"
