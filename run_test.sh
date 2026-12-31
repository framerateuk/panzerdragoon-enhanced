#!/bin/sh
# run_test.sh STEPS [SECONDS]: runs the trial copy (../panzer-trial) with PANZER_TEST steps, stops it after SECONDS (default 30).
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here/../${PANZER_DIR:-panzer-trial}" || exit 1
n=0; until cp "$here/dist/ddraw.dll" . 2>/dev/null; do n=$((n+1)); [ $n -gt 10 ] && { echo "ddraw.dll is in use: not run"; exit 1; }; sleep 1; done
rm -f shot*.bmp panzer.log
PANZER_TEST="$1" ./PANZERDG.EXE & pid=$!
i=0; while kill -0 $pid 2>/dev/null && [ $i -lt "${2:-30}" ]; do sleep 1; i=$((i+1)); done
if kill -0 $pid 2>/dev/null; then kill $pid; echo "stopped after $i s"; else wait $pid; echo "ended by itself after $i s, code $?"; fi
head -c 60000 panzer.log
