#!/usr/bin/env bash
set -euo pipefail

: "${CI_REGISTRY_IMAGE:?CI_REGISTRY_IMAGE is required}"

tag="${CI_COMMIT_SHA:0:6}"
image_root="${CI_REGISTRY_IMAGE,,}"

cargo build --release --locked \
    -p mystiko-account \
    -p mystiko-dauth

mkdir -p dist
cp target/release/mystiko-account dist/
cp target/release/mystiko-dauth dist/

for service in account dauth; do
    image="$image_root/$service:$tag"
    docker build -f Dockerfile --target "$service" -t "$image" .
    docker push "$image"
done
