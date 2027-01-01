#!/bin/sh
# Installs Project Hub, or upgrades it, on a Linux server with Docker. Needs no internet connection.
#
# Usage: ./install.sh [--port 8080] [--local-only | --whole-network] [--secure-cookies] [--backups FOLDER]
#
#   --port            The port people open in their browser. An upgrade keeps the present one.
#   --local-only      Only this computer can reach it, such as when a web server in front provides HTTPS.
#   --whole-network   Other computers can reach it. This is how a new installation starts.
#   --secure-cookies  Use when people reach it over HTTPS. An upgrade remembers this.
#   --backups         Keeps backups in this folder, such as on another disk. An upgrade remembers this.
set -eu
started_in=$PWD
cd "$(dirname "$0")"

NAME=project-hub
OLD=project-hub-old
VERSION=$(cat VERSION)
publish=""
address="unset"
options=""
backups=""

while [ $# -gt 0 ]; do
    case "$1" in
        --port) publish="${2:?--port needs a number}"; shift ;;
        --local-only) address="127.0.0.1:" ;;
        --whole-network) address="" ;;
        --secure-cookies) options="--secure-cookies" ;;
        --backups) backups="${2:?--backups needs a folder}"; shift ;;
        *) sed -n '2,10s/^# \{0,1\}//p' "$0"; exit 1 ;;
    esac
    shift
done

exists() { docker container inspect "$1" >/dev/null 2>&1; }

command -v docker >/dev/null || { echo "Docker isn't installed. See https://docs.docker.com/engine/install"; exit 1; }
docker info >/dev/null 2>&1 || { echo "Docker isn't running, or you need to run this with sudo."; exit 1; }
if exists "$OLD" && exists "$NAME"; then
    echo "An earlier upgrade was interrupted, and left a container called $OLD."
    echo "If Project Hub works, run this and try again: docker rm $OLD"
    exit 1
elif exists "$OLD"; then
    echo "An earlier upgrade was interrupted. Carrying on from there."
    docker rename "$OLD" "$NAME"
fi

echo "Loading Project Hub $VERSION..."
docker load --quiet --input project-hub-image.tar.gz >/dev/null

if exists "$NAME"; then
    echo "Stopping the present version. Your data stays where it is, in the project-hub-data volume."
    # Keep the address and options it was started with, unless new ones were given.
    present=$(docker inspect --format '{{with index .HostConfig.PortBindings "8080/tcp"}}{{with index . 0}}{{.HostIp}}:{{.HostPort}}{{end}}{{end}}' "$NAME")
    publish="${publish:-${present##*:}}"
    if [ "$address" = unset ] && [ -n "${present%:*}" ]; then address="${present%:*}:"; fi
    case "$(docker inspect --format '{{.Config.Cmd}}' "$NAME")" in *--secure-cookies*) options="--secure-cookies" ;; esac
    backups="${backups:-$(docker inspect --format '{{range .Mounts}}{{if eq .Destination "/backups"}}{{.Source}}{{end}}{{end}}' "$NAME")}"
    docker stop "$NAME" >/dev/null
    docker rename "$NAME" "$OLD"
fi
publish="${publish:-8080}"
[ "$address" != unset ] || address=""
if [ -n "$backups" ]; then
    case "$backups" in /*) ;; *) backups="$started_in/$backups" ;; esac
    # Project Hub runs as user 1000 inside its container, and needs to write here.
    [ -d "$backups" ] || { mkdir -p "$backups" && chown 1000:1000 "$backups"; }
    set -- --volume "$backups:/backups"
    options="$options --backups /backups"
fi

go_back() {
    echo "Project Hub $VERSION didn't start. It said:"
    docker logs "$NAME" 2>&1 | tail -n 20 || true
    docker rm --force "$NAME" >/dev/null 2>&1 || true
    if exists "$OLD"; then
        docker rename "$OLD" "$NAME"
        docker start "$NAME" >/dev/null && echo "The version you had is running again."
    fi
    exit 1
}

echo "Starting Project Hub $VERSION..."
# shellcheck disable=SC2086 # The options are ours, and may be empty.
docker run --detach --name "$NAME" --publish "$address$publish:8080" --volume project-hub-data:/data "$@" \
    "project-hub:$VERSION" serve $options >/dev/null || go_back

# An upgrade backs up all your data first, so allow it time.
waited=0
until docker logs "$NAME" 2>&1 | grep -q "is running at"; do
    [ "$(docker inspect --format '{{.State.Running}}' "$NAME")" = true ] || go_back
    waited=$((waited + 1))
    [ "$waited" -lt 1800 ] || go_back
    sleep 1
done
docker update --restart unless-stopped "$NAME" >/dev/null
docker logs "$NAME" 2>&1 | grep "backup of how it was" || true
if exists "$OLD"; then docker rm "$OLD" >/dev/null; fi

echo "Project Hub $VERSION is running. Open http://localhost:$publish, or use this server's name in place of localhost."
echo "If this is a new installation, create the first administrator now. Until then, anyone who can open the page could."
