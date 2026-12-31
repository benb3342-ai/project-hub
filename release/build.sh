#!/bin/sh
# Builds the release file, which holds everything needed to install Project Hub offline.
#
# Usage: release/build.sh [extra options for docker build]
#
# Needs Docker, Rust, Node.js and Python, and an internet connection. The result is in target/release-files.
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
NAME="project-hub-$VERSION-linux-amd64"
FOLDER="target/release-files/$NAME"

if [ -n "$(git status --porcelain)" ]; then
    echo "Commit your changes first, so the source code in the release matches the program."
    exit 1
fi
rm -rf target/release-files
mkdir -p "$FOLDER"

docker build --platform linux/amd64 --tag "project-hub:$VERSION" --tag project-hub:latest "$@" .
docker save "project-hub:$VERSION" project-hub:latest | gzip >"$FOLDER/project-hub-image.tar.gz"
container=$(docker create "project-hub:$VERSION")
docker cp "$container:/project-hub" "$FOLDER/project-hub"
docker rm "$container" >/dev/null

(cd web && npm ci --silent)
python3 release/licences.py >"$FOLDER/THIRD-PARTY.txt"
git archive --prefix="project-hub-$VERSION/" --output="$FOLDER/project-hub-$VERSION-source.tar.gz" HEAD
cp release/install.sh release/INSTALL.md LICENSE "$FOLDER/"
echo "$VERSION" >"$FOLDER/VERSION"

cd target/release-files
tar -czf "$NAME.tar.gz" "$NAME"
sha256sum "$NAME.tar.gz" >"$NAME.tar.gz.sha256"
echo "Built target/release-files/$NAME.tar.gz"
