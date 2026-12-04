# Hometrainer

A small self-hosted training app for a Bluetooth FTMS smart trainer (built for a Van Rysel D500):
ride along a virtual journey (e.g. Paris → Brest) on a map, with the trainer following the route's
grade, and keep a ride history. Browser only: Chrome or Edge on Android or a laptop (Web Bluetooth;
no iOS/Safari).

- Product and technical spec: [docs/SPEC.md](docs/SPEC.md)
- Hardware notes, constraints and status: [CLAUDE.md](CLAUDE.md)
- BLE debugging tool (single HTML file, no server needed): [prototype/index.html](prototype/index.html)

## Deployment

```
Android / laptop ──HTTPS──► Nginx Proxy Manager (other host) ──HTTP──► server:8080 ─► app
                                                                          ./data   (SQLite)
                                                                          ./backups (nightly)
```

Two containers run on the Ubuntu server (`docker-compose.yml`):

- `app`: the Rust server. Its SQLite database is `./data/hometrainer.db`.
- `backup`: a nightly `sqlite3 .backup` snapshot into `./backups`, gzipped and checked with
  `PRAGMA integrity_check`; the newest `BACKUP_KEEP` are kept.

### 1. Server

Needs Docker with the compose plugin.

```sh
git clone <this repo> hometrainer && cd hometrainer
cp .env.example .env        # set BASE_URL to the public https:// URL; see below
mkdir -p data backups       # must be owned by APP_UID:APP_GID (default 1000:1000)
docker compose up -d --build
docker compose ps           # app should become "healthy"
```

`.env` settings:

| Variable | Default | Meaning |
|---|---|---|
| `BASE_URL` | `http://localhost:8080` | Public URL, no trailing slash. Used in invite links. With `https://` the session cookie gets the `Secure` flag, so set it to the real HTTPS URL. |
| `PORT` | `8080` | Host port the proxy forwards to. |
| `APP_UID` / `APP_GID` | `1000` | Owner of `./data` and `./backups` on the host (`id -u`, `id -g`). Both containers run as this user. |
| `TZ` | `Europe/Paris` | Time zone of the backup schedule. |
| `BACKUP_AT` | `03:30` | Daily snapshot time (local time in `TZ`). |
| `BACKUP_KEEP` | `14` | Snapshots to keep. |
| `RUST_LOG` | `hometrainer=info,tower_http=info` | Log level. |

If the containers can't write `./data`: `sudo chown -R 1000:1000 data backups` (or your
`APP_UID:APP_GID`).

Updating: `git pull && docker compose up -d --build`. Migrations run on start-up.

### 2. Nginx Proxy Manager (on the other host)

Add a **Proxy Host**:

- **Details**: domain name = the host of `BASE_URL`; scheme `http`; forward hostname/IP = the
  Ubuntu server's LAN IP; forward port = `PORT` (8080). Turn on **Websockets Support** and
  **Block Common Exploits**.
- **SSL**: request a Let's Encrypt certificate, turn on **Force SSL** and **HTTP/2 Support**.
  HTTPS is mandatory, not just nice: Web Bluetooth only works on HTTPS pages (or `localhost`).
- **Advanced**, custom Nginx configuration:

  ```nginx
  # Server-sent events (live tracking, planned) must not be buffered.
  proxy_buffering off;
  proxy_read_timeout 1h;
  # GPX uploads go up to 32 MB, ride uploads up to 16 MB.
  client_max_body_size 32m;
  ```

NPM appends the client address to `X-Forwarded-For`; the app uses its last entry as the client IP
for the login rate limit (10 failed attempts per IP or username per 15 minutes). Don't publish
port 8080 to the internet directly: only the proxy host should reach it, otherwise that header
could be forged. On the Ubuntu server, for example:

```sh
sudo ufw allow from <npm-host-ip> to any port 8080 proto tcp
```

Note that Docker's published ports bypass `ufw` rules; if the server is exposed directly, bind the
port to the LAN address instead, e.g. `PORT=192.168.1.10:8080` in `.env`.

### 3. First account (admin)

Accounts are created only through invite links. On the first start, with no user in the
database, the app logs a one-time admin invite:

```sh
docker compose logs app | grep invite
# no account yet: create the admin account at https://ride.example.org/invite/<token>
```

Open it, choose a username and password. The link is valid for 7 days and is printed again on
every restart until the admin account exists.

### 4. More accounts

There is no invite page yet (planned for v3). To invite someone, create an invite from the shell
(the `backup` container has `sqlite3`); `created_by` must be an existing user id, and an invite
with a creator makes a regular, non-admin account:

```sh
docker compose exec backup sqlite3 /data/hometrainer.db \
  "INSERT INTO invites (token, created_by, expires_at)
   VALUES (lower(hex(randomblob(32))), 1, unixepoch() + 7 * 86400)
   RETURNING token;"
```

Send `<BASE_URL>/invite/<token>`. Each link works once, for 7 days.

### 5. Install on the phone

Open the site in Chrome on Android, log in, then **⋮ → Add to home screen / Install app**. It
opens full screen like an app. Pairing the trainer always starts from a tap on **Connect trainer**
(a browser rule), and the screen stays on during a ride.

## Backups

Snapshots are `./backups/hometrainer-YYYYMMDD-HHMMSS.db.gz`. Take one now:

```sh
docker compose exec backup backup.sh
docker compose logs backup        # "wrote /backups/…" or the error
```

Copy `./backups` off the server from time to time (it sits on the same disk as the database).

### Restoring a backup

```sh
docker compose stop app
mv data/hometrainer.db data/hometrainer.db.broken      # keep the old one until you are sure
rm -f data/hometrainer.db-wal data/hometrainer.db-shm  # stale WAL files would corrupt the restore
gunzip -c backups/hometrainer-20261203-033000.db.gz > data/hometrainer.db
chown "$(id -u):$(id -g)" data/hometrainer.db          # must match APP_UID:APP_GID
docker compose start app
docker compose logs -f app
```

Everything (accounts, sessions, journeys, rides) comes back as it was at the snapshot. Rides recorded
after the snapshot are lost on the server, but a ride still waiting in a phone's browser storage
is sent again the next time the ride page is opened; a ride already on the server is never
duplicated.

## Development

Needs Rust (stable) and [`just`](https://github.com/casey/just). No Node/npm: the stylesheet is
built by the Tailwind standalone CLI, downloaded by `scripts/fetch-tools.sh`.

```sh
just dev       # build the CSS, run the server on http://localhost:8080 (database in ./data)
just css-watch # in another terminal, to rebuild the CSS on template changes
just check     # cargo test + clippy (+ JS tests with node --test when Node 22+ is installed)
```

`localhost` counts as a secure origin, so Web Bluetooth works there on a laptop. To ride from the
phone during development, use the deployed HTTPS site, or Chrome's port forwarding
(`chrome://inspect` → *Port forwarding* `8080 → localhost:8080`) over USB.

Server configuration comes from the environment: `BIND` (default `0.0.0.0:8080`), `DATABASE_URL`
(default `sqlite://data/hometrainer.db`), `BASE_URL` (default `http://localhost:8080`).

## License

See [LICENSE](LICENSE).
