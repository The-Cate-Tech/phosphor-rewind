#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
#
# Puts restic's unchanged source, with everything it needs to build offline, in
# third_party/restic. Rocky has restic only in EPEL, so Rewind carries its own.
#   bash build-aux/restic.sh
# To move to a newer restic, change both lines and look at its release notes.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=v0.19.1
COMMIT=6aa3a516ce654808a1f28f9fa21e9b7c8e6e90bf

rm -rf third_party/restic && mkdir -p third_party
git -c advice.detachedHead=false clone -q --depth 1 -b "$VERSION" https://github.com/restic/restic third_party/restic
[[ "$(git -C third_party/restic rev-parse HEAD)" == "$COMMIT" ]] || { echo "restic $VERSION isn't the commit it was" >&2; exit 1; }
cd third_party/restic
# Not needed to build, and contrib has a spec file that rpmbuild -ta would trip over.
rm -rf .git .github contrib doc docker changelog
go mod verify >/dev/null
go mod vendor

# The licence of every part that ends up in the program.
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
CGO_ENABLED=0 go build -mod=vendor -trimpath -tags disable_grpc_modules -o "$OUT/restic" ./cmd/restic
{
    echo "restic $VERSION (https://github.com/restic/restic) and the Go modules compiled into it."
    echo; echo "==== restic"; cat LICENSE
    for m in $(go version -m "$OUT/restic" | awk '$1 == "dep" { print $2 }'); do
        d="vendor/$m"
        while :; do
            f="$(find "$d" -maxdepth 1 -type f \( -iname 'licen[sc]e*' -o -iname 'copying*' -o -iname 'notice*' \) 2>/dev/null | sort)"
            [[ -n "$f" || "$d" == vendor ]] && break
            d="$(dirname "$d")"
        done
        [[ -n "$f" ]] || { echo "no licence found for $m" >&2; exit 1; }
        echo; echo "==== $m"
        while read -r x; do cat "$x"; echo; done <<< "$f"
    done
    echo; echo "==== Go standard library"; cat "$(go env GOROOT)/LICENSE" 2>/dev/null || cat /usr/share/licenses/golang/LICENSE
} > LICENSES-ALL.txt
echo "third_party/restic is ready: $(grep -c '^==== ' LICENSES-ALL.txt) licences"
