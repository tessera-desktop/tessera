#!/bin/sh
# Test the real listener and private D-Bus contract. Agent fixtures replace
# the helper entry point. Session tests do not link any sd-login functions.
set -eu
cd "$(dirname "$0")"
testdir=$(mktemp -d)
trap 'rm -rf "$testdir"' EXIT
for source in test.c test-bus.c; do
    # shellcheck disable=SC2046
    "${CC:-cc}" -std=gnu11 -Wall -Wextra -Werror "$source" \
        $(pkg-config --cflags --libs polkit-agent-1 gio-unix-2.0) \
        -o "$testdir/conversation"
    G_DEBUG=fatal-warnings "$testdir/conversation"
done
# shellcheck disable=SC2046
"${CC:-cc}" -std=gnu11 -Wall -Wextra -Werror test-session.c \
    $(pkg-config --cflags libsystemd) -o "$testdir/session"
"$testdir/session"
