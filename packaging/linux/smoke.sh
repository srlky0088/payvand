#!/usr/bin/env bash
# Headless X11 smoke test for the Payvand GTK 4 app.
#
# Starts the app on the current X display (run under xvfb-run), samples RSS
# and idle CPU, captures the root window, and checks for a clean exit.
# Usage: smoke.sh BIN OUTDIR
set -euo pipefail

BIN=$1
OUT=$2
mkdir -p "$OUT"
DB_DIR=$(mktemp -d)
DB="$DB_DIR/library.json"
export GDK_BACKEND=x11
export NO_AT_BRIDGE=1

"$BIN" --version | tee "$OUT/version.txt"
fc-list ':lang=fa' family | sort -u > "$OUT/fonts-persian.txt" || true

dbus-run-session -- "$BIN" --db "$DB" --exit-after-ms 9000 \
  >"$OUT/app-stdout.txt" 2>"$OUT/app-stderr.txt" &
WRAP=$!

# Wait for the GUI process (the dbus wrapper's child) to appear.
PID=""
for _ in $(seq 1 50); do
  PID=$(pgrep -x payvand | tail -n 1 || true)
  [ -n "$PID" ] && break
  sleep 0.2
done
if [ -z "$PID" ]; then
  echo "GUI process did not start" | tee -a "$OUT/result.txt"
  wait "$WRAP" || true
  exit 1
fi

sleep 4
TICK=$(getconf CLK_TCK)
ticks() { awk '{print $14 + $15}' "/proc/$PID/stat"; }
T1=$(ticks)
sleep 3
T2=$(ticks)
RSS_KB=$(ps -o rss= -p "$PID" | tr -d ' ')
IDLE_CPU=$(awk -v a="$T1" -v b="$T2" -v t="$TICK" 'BEGIN { printf "%.2f", (b - a) / t / 3 * 100 }')

import -window root "$OUT/screenshot-x11.png"

set +e
wait "$WRAP"
CODE=$?
set -e

{
  echo "exit_code=$CODE"
  echo "rss_kib_after_4s=$RSS_KB"
  echo "idle_cpu_percent_3s=$IDLE_CPU"
  echo "display=$DISPLAY backend=$GDK_BACKEND"
} | tee "$OUT/result.txt"

# Per-page captures: each page starts the app directly on that page, so every
# screen is inspected visually (RTL layout, labels, guidance text).
for PAGE in home help documents templates identities trust new verify; do
  dbus-run-session -- "$BIN" --db "$DB" --page "$PAGE" --exit-after-ms 6000 \
    >/dev/null 2>"$OUT/page-$PAGE-stderr.txt" &
  PWRAP=$!
  sleep 3
  import -window root "$OUT/page-$PAGE.png" || true
  wait "$PWRAP" || true
done

# Dialog captures. The first run seeds a demo identity and a two-signer
# agreement into the (empty) temporary library, so the signing dialog has
# real content.
for DLG in new-identity add-trust sign; do
  dbus-run-session -- "$BIN" --db "$DB" --seed-demo --dialog "$DLG" --exit-after-ms 12000 \
    >/dev/null 2>"$OUT/dialog-$DLG-stderr.txt" &
  DWRAP=$!
  sleep 8
  import -window root "$OUT/dialog-$DLG.png" || true
  wait "$DWRAP" || true
done

# Dark-theme captures: the colours must follow the theme (the user runs a
# dark GTK theme on Mabox). Adwaita:dark is the stock dark variant.
for PAGE in home identities; do
  GTK_THEME=Adwaita:dark dbus-run-session -- "$BIN" --db "$DB" --page "$PAGE" --exit-after-ms 6000 \
    >/dev/null 2>"$OUT/dark-$PAGE-stderr.txt" &
  KWRAP=$!
  sleep 4
  import -window root "$OUT/dark-$PAGE.png" || true
  wait "$KWRAP" || true
done
GTK_THEME=Adwaita:dark dbus-run-session -- "$BIN" --db "$DB" --seed-demo --dialog sign --exit-after-ms 12000 \
  >/dev/null 2>"$OUT/dark-sign-stderr.txt" &
KWRAP=$!
sleep 8
import -window root "$OUT/dark-dialog-sign.png" || true
wait "$KWRAP" || true

# Dracula captures: the theme the user reported as unreadable on Mabox.
# The theme is fetched and pinned by the workflow into ~/.themes/Dracula.
if [ -d "$HOME/.themes/Dracula/gtk-4.0" ]; then
  for PAGE in home identities; do
    GTK_THEME=Dracula dbus-run-session -- "$BIN" --db "$DB" --page "$PAGE" --exit-after-ms 6000 \
      >/dev/null 2>"$OUT/dracula-$PAGE-stderr.txt" &
    DWRAP=$!
    sleep 4
    import -window root "$OUT/dracula-$PAGE.png" || true
    wait "$DWRAP" || true
  done
  GTK_THEME=Dracula dbus-run-session -- "$BIN" --db "$DB" --seed-demo --dialog sign --exit-after-ms 12000 \
    >/dev/null 2>"$OUT/dracula-sign-stderr.txt" &
  DWRAP=$!
  sleep 8
  import -window root "$OUT/dracula-dialog-sign.png" || true
  wait "$DWRAP" || true
else
  echo "Dracula theme not installed; Dracula captures skipped" | tee -a "$OUT/result.txt"
fi

if grep -E "Gtk-(CRITICAL|ERROR)|panicked" "$OUT/app-stderr.txt" >/dev/null; then
  echo "GTK critical errors found:" | tee -a "$OUT/result.txt"
  grep -E "Gtk-(CRITICAL|ERROR)|panicked" "$OUT/app-stderr.txt" | tee -a "$OUT/result.txt"
  exit 1
fi
[ "$CODE" -eq 0 ]
