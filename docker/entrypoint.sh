#!/bin/sh
mkdir -p /data /db /roms
[ -f /data/config.toml ] || cp /etc/rompatcher/config.toml /data/config.toml 2>/dev/null
exec /rompatcher "$@"