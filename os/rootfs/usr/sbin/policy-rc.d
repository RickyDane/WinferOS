#!/bin/sh
# Debian asks this before a package starts its service. What agents install (winfer-install) must not:
# a database as root's service is nobody's wish. Updates restart theirs as always.
[ -z "${WINFER_INSTALL:-}" ] || exit 101
exit 0
