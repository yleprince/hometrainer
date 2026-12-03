#!/bin/sh
# Nightly SQLite snapshot of the app database.
#   backup.sh           take one snapshot now
#   backup.sh --daemon  take one every day at $BACKUP_AT (local time, TZ), forever
# Snapshots are `sqlite3 .backup` copies (safe while the app writes), checked with
# `PRAGMA integrity_check`, gzipped into $BACKUP_DIR; only the newest $BACKUP_KEEP are kept.
set -eu

DB="${DB_PATH:-/data/hometrainer.db}"
DIR="${BACKUP_DIR:-/backups}"
KEEP="${BACKUP_KEEP:-14}"
AT="${BACKUP_AT:-03:30}"

log() { echo "$(date '+%Y-%m-%d %H:%M:%S') backup: $*"; }

snapshot() {
  if [ ! -f "$DB" ]; then
    log "no database at $DB yet, skipping"
    return 0
  fi
  name="hometrainer-$(date +%Y%m%d-%H%M%S).db"
  tmp="$DIR/.$name.tmp"
  rm -f "$tmp"
  if ! sqlite3 "$DB" ".backup '$tmp'"; then
    log "sqlite3 .backup failed"; rm -f "$tmp"; return 1
  fi
  # The copy inherits WAL mode: switch it back to a single self-contained file.
  sqlite3 "$tmp" 'PRAGMA journal_mode=DELETE;' >/dev/null
  rm -f "$tmp-wal" "$tmp-shm"
  if [ "$(sqlite3 "$tmp" 'PRAGMA integrity_check;')" != "ok" ]; then
    log "integrity check failed, snapshot discarded"; rm -f "$tmp"; return 1
  fi
  gzip -c "$tmp" > "$tmp.gz" && rm -f "$tmp" && mv "$tmp.gz" "$DIR/$name.gz"
  log "wrote $DIR/$name.gz"
  # Keep the newest $KEEP snapshots (names sort by date).
  ls -1 "$DIR"/hometrainer-*.db.gz 2>/dev/null | sort -r | tail -n +"$((KEEP + 1))" | while read -r old; do
    rm -f "$old" && log "removed $old"
  done
}

# Seconds from now until the next $AT (HH:MM).
seconds_until_next_run() {
  now=$(( $(date +%H | sed 's/^0//') * 3600 + $(date +%M | sed 's/^0//') * 60 + $(date +%S | sed 's/^0//') ))
  h=$(echo "$AT" | cut -d: -f1 | sed 's/^0//')
  m=$(echo "$AT" | cut -d: -f2 | sed 's/^0//')
  target=$(( ${h:-0} * 3600 + ${m:-0} * 60 ))
  wait=$(( target - now ))
  [ "$wait" -le 0 ] && wait=$(( wait + 86400 ))
  echo "$wait"
}

if [ "${1:-}" = "--daemon" ]; then
  log "daily snapshot at $AT ($(date +%Z)), keeping $KEEP"
  while true; do
    sleep "$(seconds_until_next_run)"
    snapshot || log "snapshot failed"
    sleep 60 # step past the scheduled minute
  done
else
  snapshot
fi
