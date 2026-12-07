# Ground service

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

`cfb-ground` (crate `crates/cfb-ground`):

| Part | What it does |
|---|---|
| UDP receiver (in the WireGuard tunnels, `10.66.0.1:7400`) | Acks every frame; stores each once (SQLite); box and link from the tunnel address `10.66.<link>.<box>` |
| Store (`/var/lib/cfb-ground/cfb.db`) | `frames` (all messages, dedup on box+seq+time+type), `positions` (indexed track), `duplicates` (resend counter), `file_chunks` / `files` (file transfer); schema version 2, a version-1 database is upgraded in place |
| Files (`--files-dir /var/lib/cfb-ground/files`) | Files from the boxes' outboxes (flight data, data logs, QAR copies): chunks in any order, reassembled when complete, SHA-256 checked, stored as `<box>/<id>-<name>`; a corrupt file is reported as an event |
| Web view (`127.0.0.1:8090`) | Fleet overview, per-box map (Leaflet + OpenStreetMap tiles), files and events; JSON API `/api/boxes`, `/api/track`, `/api/events`, `/api/files`; downloads `/file` |
| Users (`--users-file /etc/cfb-ground/users`) | HTTP Basic accounts, roles `viewer` and `admin` (downloads); PBKDF2-HMAC-SHA256 hashes; add with `cfb-ground --add-user NAME ROLE` (password on stdin); the view token stays for scripts (viewer role) |
| Retention (`--retain-days N`) | Hourly: deletes frames, positions and files older than N days; unfinished files after 30 days |
| Alerts (`--alert-exec PROG`) | For each event matching `--alert-match` (default `EXC |ADVISORY|EMERGENCY|FAULT|FILE .* discarded`): runs `PROG <box> <type> <text>` without a shell (mail, SMS, chat webhook script); deduplicated for 10 min, at most 30 per minute |
| SBD webhook (`POST /sbd?token=…`) | Iridium deliveries from the service provider (form fields `imei`, `data` hex, …); box id `imei-<IMEI>`; provider retries are deduplicated |
| OTA package server (`cfb-ota-http`) | Serves `/srv/cfb` inside the tunnel |
| Tools | `--decode-sbd <hex>`, `--encode-sbd "<text>"` (MT payload for the provider API), `--add-user NAME ROLE` |

Set up with `scripts/make-wg.sh` and `ground/install-ground.sh` (creates the
view and webhook tokens). Publish the web view and webhook only through a
TLS reverse proxy (Caddy, nginx). Test plan: [docs/10](../docs/10-bench-and-portable-test.md).

Map tiles: the OpenStreetMap public tile server is fine for development;
for a product use a commercial tile provider (OSM tile usage policy).

Backups: copy the database with `sqlite3 cfb.db ".backup cfb-backup.db"`
(safe while running, WAL mode) and the files directory, e.g. nightly.
Still to do for a larger fleet backend: single sign-on, an alert
configuration UI, multi-tenant separation per operator.
