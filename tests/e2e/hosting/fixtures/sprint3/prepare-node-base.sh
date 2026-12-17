#!/usr/bin/env bash
# Rewrite only the staged build context when the hosted qualifier provides its base.
set -euo pipefail
test -n "${FUSIONPANEL_S43_NODE_BASE:-}" || exit 0
case "$FUSIONPANEL_S43_NODE_BASE" in
  fusionpanel-s43-node-base:*) ;;
  *) exit 2 ;;
esac
file=$1
tmp="$file.tmp"
{ printf 'FROM %s\n' "$FUSIONPANEL_S43_NODE_BASE"; sed -n '/^COPY start-node.sh/,$p' "$file"; } > "$tmp"
mv -- "$tmp" "$file"
