#!/bin/sh
# Publishes the version in Cargo.toml as a release on GitHub, if it is ready.
#
# A version is ready once its notes are in release/notes, in a file such as 1.17.0.md.
# Without that file, or if the version is already published, this does nothing.
#
# GitHub runs this after the tests pass on main. It needs the same tools as build.sh, and gh.
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
TAG="v$VERSION"
NOTES="release/notes/$VERSION.md"

if [ ! -f "$NOTES" ]; then
    echo "Nothing to publish: there is no $NOTES."
    exit 0
fi
if gh release view "$TAG" >/dev/null 2>&1; then
    echo "Nothing to publish: $TAG is already released."
    exit 0
fi

release/build.sh

# This uploads the files before it makes the release public, so nobody sees one without its install file.
gh release create "$TAG" --draft --target "$(git rev-parse HEAD)" --title "Project Hub $VERSION" --notes-file "$NOTES" \
    target/release-files/*.tar.gz target/release-files/*.sha256

# Rehearsal only: look at the unpublished draft, then delete it.
gh release view "$TAG" --json isDraft,name,body,targetCommitish,assets --jq '{isDraft,name,body,targetCommitish,assets:[.assets[]|{name,size}]}'
gh release delete "$TAG" --yes
