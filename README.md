# Project Hub

Project planning for small teams, in one program you run on your own server. It works with no internet connection.

Project Hub is at an early stage. Agile and waterfall planning, estimates and the wiki work today; Git links come next.

## What it does

- **Work items:** epics, features, stories, bugs and tasks, with comments, files, labels and a full history.
- **Backlog and sprints:** drag work into order, plan it into sprints, and follow a burndown chart.
- **Boards:** Kanban columns you can rename and reorder, grouped by person or epic.
- **Timeline:** drag bars to plan waterfall work, link tasks that wait for each other, set milestones, and turn hours into dates using your working week.
- **Estimates:** build a basis of estimate from tasks, hours, skills, and hourly or day rates. Turn an approved estimate into work items and compare it with the time recorded.
- **Wiki:** Markdown pages with version history and links to work items.
- **People:** accounts and roles for each project. Admins can change settings, members can change work, and viewers can look.
- **Backups:** everything in one file, restored with one command.

## Install with Docker

```sh
docker compose up --build --detach
```

Open <http://localhost:8080> and create the first administrator. Do this straight away, because until then anyone who can reach the address can do it.

Everything is kept in the `project-hub-data` volume.

### On a server with no internet connection

Build the image on a computer that has a connection, and save it to a file:

```sh
docker build --tag project-hub .
docker save project-hub | gzip > project-hub.tar.gz
```

Copy that file and `compose.yaml` to the server, then run:

```sh
docker load < project-hub.tar.gz
docker compose up --no-build --detach
```

## Install without Docker

You need [Rust](https://rustup.rs) 1.89 or later and [Node.js](https://nodejs.org) 22 or later to build it. The finished program needs neither.

```sh
(cd web && npm ci && npm run build)
cargo build --release
./target/release/project-hub serve --data /var/lib/project-hub --listen 0.0.0.0:8080
```

Run `project-hub --help` to see every option.

## Upgrade

Make a backup first. An upgrade changes the stored data, and an older version can't open it afterwards.

With Docker, build or load the new image as above and run the same `docker compose up` command again. Without Docker, replace the program and restart it. Your data is updated when it starts.

## Use HTTPS

Project Hub serves plain HTTP. If people reach it over a network you don't fully trust, put a web server such as Caddy or nginx in front to provide HTTPS, and add `--secure-cookies`.

## Back up and restore

An administrator can download a backup from the Admin page. You can also make one from the command line while Project Hub is running:

```sh
project-hub backup project-hub-backup.tar --data /var/lib/project-hub
```

With Docker, save it into the data volume and then copy it out:

```sh
docker compose exec project-hub /project-hub backup /data/backup.tar --data /data
docker compose cp project-hub:/data/backup.tar .
```

To restore, give an empty data folder:

```sh
project-hub restore project-hub-backup.tar --data /var/lib/project-hub-new
```

With Docker, into a new volume:

```sh
docker run --rm --volume project-hub-new:/data --volume "$PWD/backup.tar:/backup.tar:ro" project-hub restore /backup.tar
```

A backup holds password hashes and every attached file, so keep it private.

## Work on the code

| Folder | What it holds |
| --- | --- |
| `src` | The server, in Rust. Start with `lib.rs`; `src/schema` shows how data is stored. |
| `src/api` | The JSON API, one file per subject. `mod.rs` lists every address. |
| `web/src` | The web interface, in TypeScript and React, one file per screen. |
| `tests` | API tests, browser walkthroughs, an offline check and a load test. |

Run the server with `cargo run -- serve`, and the web interface with `npm run dev` in `web`. It reloads as you edit.

```sh
cargo test                                       # API tests
node tests/browser/sprint.mjs target/release/project-hub     # browser walkthroughs, need Playwright
node tests/browser/planning.mjs target/release/project-hub
python3 tests/load.py target/release/project-hub    # 30 people at once
```

To prove nothing needs the internet, run the walkthrough with networking blocked:

```sh
sudo unshare --net python3 tests/offline.py node tests/browser/planning.mjs target/release/project-hub
```

## Roadmap

1. ~~Agree the design and set up the repository.~~
2. ~~Core planning: logins, projects, work items, backlog, Kanban and sprint boards.~~
3. ~~Wiki and waterfall planning: linked pages, timeline, dependencies, milestones, and a basis of estimate with hours, skills and rates.~~
4. Git links (GitHub, and Forgejo for air-gapped sites), offline upgrades and the first full release.
5. SAFe 6 planning for several teams, at the Essential level.

## Licence

[GNU Affero General Public License v3.0](LICENSE)
