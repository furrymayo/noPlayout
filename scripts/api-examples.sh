#!/bin/bash
# The four Take ID requests Settings → Remote control lists (UI.md §2.7), plus the D-032 (b)
# action route, as curl commands for the docs and for a Companion "Generic HTTP" button.
# Usage: scripts/api-examples.sh [TAKE_ID] [HOST:PORT]   (defaults: 10, 127.0.0.1:8686)
# With an access token set (Settings → Remote control → Advanced) add: -H "Authorization: Bearer <token>".
set -u
N=${1:-10}
HOST=${2:-127.0.0.1:8686}
API="http://$HOST/api/v1"
echo "# Cue (select + preload) item $N"
echo "curl -X POST $API/takeid/$N/cue"
echo "# Take item $N (cue + take in one: the Stream Deck button)"
echo "curl -X POST $API/takeid/$N/take"
echo "# Next step of item $N while it is on air"
echo "curl -X POST $API/takeid/$N/next-step"
echo "# Out (animated exit) of item $N"
echo "curl -X POST $API/takeid/$N/out"
echo "# Run a graphic action on the on-air instance of item $N (D-032 b), payload as the body"
echo "curl -X POST -H 'Content-Type: application/json' -d '{\"team\":\"home\",\"points\":2}' $API/takeid/$N/action/addPoints"
echo "# Answers: 200 (or 202 while the renderer restarts) with the dispatch; 404 \"No item $N in this show\";"
echo "# 409 \"$N <name> isn't on air\"; 422 with the field errors. Events: ws://$HOST/ws/events"
if [ "${RUN:-0}" = "1" ]; then
  echo "# RUN=1: firing the take now"
  curl -sS -X POST "$API/takeid/$N/take"; echo
fi
