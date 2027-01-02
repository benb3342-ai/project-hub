# Installing Project Hub

Everything needed is in this folder, so none of these steps use the internet. You need a computer with an Intel or AMD processor and [Docker](https://docs.docker.com/engine/install).

## Install or upgrade on Linux

Copy the release file to the server, then run:

```sh
tar -xzf project-hub-*-linux-amd64.tar.gz
cd project-hub-*-linux-amd64
./install.sh
```

Open `http://your-server:8080` and create the first administrator straight away.

The same command upgrades an existing installation. It keeps your data, port and settings. If the new version doesn't start, it puts the old one back.

Options: `--port 80` changes the port, `--local-only` lets only this computer connect, `--secure-cookies` is for use with HTTPS, and `--backups` is described under [Backups](#backups).

## Install or upgrade on Windows or macOS

This suits trying it out on your own computer with Docker Desktop. In a terminal, from this folder:

```sh
docker load -i project-hub-image.tar.gz
docker rm -f project-hub
docker run -d --name project-hub --restart unless-stopped -p 127.0.0.1:8080:8080 -v project-hub-data:/data project-hub
```

The second command removes the old version, not your data. On a new installation it only says there is nothing to remove.

## If someone loses their phone

People who use two-step sign-in can get in with one of their recovery codes. If those are lost too, an administrator can turn it off for them on the Admin page. If you are the only administrator, run this on the server:

```sh
docker exec project-hub /project-hub two-step-off you@example.com --data /data
```

## Sign in with company accounts

People can sign in with their account from Active Directory, or any other directory that uses LDAP. An administrator sets this up under **Company accounts** on the Admin page. You need:

- The address of the directory. Use `ldaps://` if you can. With `ldap://` the connection becomes private once it opens, unless you say otherwise.
- The part of it that people are in, such as `OU=Staff,DC=example,DC=com`.
- An account that can read it, for Project Hub to look people up with. For Active Directory, `project-hub@example.com` works as well as the full name.
- The certificate of your certificate authority, if your organisation issues its own.

The settings are tried out as you save them, and aren't turned on unless they work. Project Hub passes each password to the directory to check, and never keeps it.

People who already have an account here go on using their password until you edit them and choose **Signs in with their company account**. Administrators keep a password here as well, so that they can get in when the directory is down. Project Hub checks every hour for people who have left the directory or been turned off in it, and locks them out.

## Send emails

Project Hub can send people what is new in their inbox. An administrator sets this up under **Email** on the Admin page, with the details of your own mail server. Nothing is sent until then. Each person chooses what to get on their own page, by clicking their name.

If emails stop getting through, administrators see why on Home. News waits until the mail server is back.

The passwords you give for the mail server and the directory are kept in Project Hub's data, and so in its backups. Keep both private.

## Backups

Project Hub backs up everything each night and keeps the last seven. An administrator can change the time and the number, make one straight away, or download one, on the Admin page. If a backup fails, administrators see why on their Home page.

These backups sit beside your data, so on their own they don't protect you if the disk fails. To keep them on another disk or a network folder on Linux, run the installer with that folder:

```sh
./install.sh --backups /mnt/other-disk/project-hub
```

If the folder already exists, let Project Hub write to it first with `sudo chown 1000:1000 /mnt/other-disk/project-hub`.

On Windows or macOS, add the folder when you start it, here `C:\ProjectHubBackups`:

```sh
docker rm -f project-hub
docker run -d --name project-hub --restart unless-stopped -p 127.0.0.1:8080:8080 -v project-hub-data:/data -v C:\ProjectHubBackups:/backups project-hub serve --backups /backups
```

Backups hold password hashes, access tokens and every attached file, so keep the folder private.

To restore a backup, load it into a new volume and run Project Hub from there. If the backup is in a folder of your own, use that in place of `project-hub-data`, and leave `backups/` out of the file's path.

```sh
docker rm -f project-hub
docker run --rm -v project-hub-data:/old:ro -v project-hub-data-2:/data project-hub restore /old/backups/FILE.tar
docker run -d --name project-hub --restart unless-stopped -p 8080:8080 -v project-hub-data-2:/data project-hub
```

## Go back to an earlier version

When an upgrade changes how data is stored, Project Hub first saves a full backup in the `backups` folder of its data. The log names the file:

```sh
docker logs project-hub
```

To go back, restore that backup into a new volume with the earlier version, and run it from there. Anything added since the upgrade is lost.

```sh
docker rm -f project-hub
docker run --rm -v project-hub-data:/old:ro -v project-hub-data-2:/data project-hub:EARLIER restore /old/backups/FILE.tar
docker run -d --name project-hub --restart unless-stopped -p 8080:8080 -v project-hub-data-2:/data project-hub:EARLIER
```

Each of these backups takes as much space as your data. On Linux, you can delete ones you no longer need from `/var/lib/docker/volumes/project-hub-data/_data/backups`.

## Link Git repositories

Git is optional. Planning, the wiki, the timeline and estimates all work without it.

1. An administrator checks the **Git servers** list on the Admin page. GitHub is already there. For Forgejo, choose **Add Git server** and enter its address.
2. A project admin opens the project's **Settings**, chooses **Link a repository**, and enters the repository and an access token.

Then mention a work item, such as `WEB-12`, in a commit, branch name or pull request. It appears on that work item within five minutes.

Project Hub contacts the Git server, never the other way round, so nothing needs to be opened up in your firewall. It only reads, unless someone creates a branch from a work item. Access tokens are stored in Project Hub's data and included in backups, so give them read-only access unless you want that button. On GitHub, build results also need read access to Actions and Commit statuses.

### Forgejo on a network with no internet connection

[Forgejo](https://forgejo.org) is a free Git server that runs well beside Project Hub. On a computer with a connection, save its image to a file:

```sh
docker pull codeberg.org/forgejo/forgejo:17
docker save codeberg.org/forgejo/forgejo:17 | gzip > forgejo.tar.gz
```

Copy it to your server, then run:

```sh
docker load -i forgejo.tar.gz
docker run -d --name forgejo --restart unless-stopped -p 3000:3000 -p 222:22 -v forgejo-data:/data codeberg.org/forgejo/forgejo:17
```

Open `http://your-server:3000` to finish setting it up. [Forgejo's own guide](https://forgejo.org/docs/latest/admin/installation/docker/) covers its other settings.

When you add Forgejo to Project Hub, use the server's name or network address, not `localhost`: inside Docker, `localhost` means the container itself. With Docker Desktop you can use `http://host.docker.internal:3000`.

If Forgejo uses HTTPS with a certificate your organisation issued, paste the certificate authority's certificate into **Certificate authority** when you add the server.

## Use HTTPS

Project Hub serves plain HTTP. If people reach it over a network you don't fully trust, put a web server such as Caddy or nginx in front to provide HTTPS, and run `./install.sh --local-only --secure-cookies`.

## Run without Docker

The `project-hub` file in this folder is the whole program:

```sh
./project-hub serve --data /var/lib/project-hub --listen 0.0.0.0:8080
```

To upgrade, stop it, replace the file and start it again.

## Source code and licences

`project-hub-VERSION-source.tar.gz` holds the complete source code. Project Hub is free software under the GNU Affero General Public License, version 3, in `LICENSE`. `THIRD-PARTY.txt` lists the other software it includes.
