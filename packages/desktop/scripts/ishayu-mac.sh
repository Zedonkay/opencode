#!/usr/bin/env bash
# ishayu fork: builds this fork and installs it as "OpenCode Fork.app" in ~/Applications on a Mac
# (see FORK.md). Run from anywhere:
#   packages/desktop/scripts/ishayu-mac.sh                    release-quick profile (minutes)
#   PROFILE=release packages/desktop/scripts/ishayu-mac.sh    fully optimised (fat LTO, much slower)
#
# - Channel `stable` (compiled in): Settings offers what the official release offers (Sidebar
#   organize: List or Customize), and the app keeps the stable app's data folder
#   (~/Library/Application Support/rune-opencode.stable), so it opens with your settings and tabs.
#   Use OPENCODE_RUNE_BUILD_CHANNEL=beta for a fresh folder of its own instead.
# - Bundle id `ai.opencode.desktop.ishayu`: the updater only runs in an app whose bundle id is the
#   channel's own (`ai.opencode.desktop`), so this app never replaces itself with an official build,
#   and the official app's updater never touches it.
set -euo pipefail
cd "$(dirname "$0")/.."
export OPENCODE_RUNE_BUILD_CHANNEL=${OPENCODE_RUNE_BUILD_CHANNEL:-stable}
export OPENCODE_RUNE_BUNDLE_ID=${OPENCODE_RUNE_BUNDLE_ID:-ai.opencode.desktop.ishayu}
export OPENCODE_RUNE_APP_NAME=${OPENCODE_RUNE_APP_NAME:-OpenCode Fork}
PROFILE=${PROFILE:-release-quick}
cargo build --profile "$PROFILE" -p opencode-desktop
exec apps/desktop/scripts/bundle.sh "$PWD/target/$PROFILE/opencode-desktop" "$@"
