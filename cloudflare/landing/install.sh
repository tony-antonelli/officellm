#!/bin/sh
set -eu

MANIFEST="${OFFICELLM_MANIFEST:-https://download.officellm.vn/version.json}"
APP="${OFFICELLM_APP:-/Applications/OfficeLLM.app}"
DIR=$(dirname "$APP")

say() { printf '%s\n' "$*"; }
die() { printf 'OfficeLLM: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "this installer is for macOS. On Windows run: irm https://officellm.vn/install.ps1 | iex"
[ "$(uname -m)" = "arm64" ] || die "OfficeLLM currently ships for Apple Silicon Macs (M1 or newer) only."

say "OfficeLLM: looking up the latest version..."
json=$(curl -fsSL "$MANIFEST") || die "could not reach $MANIFEST"

info=$(OFFICELLM_JSON="$json" /usr/bin/osascript -l JavaScript -e '
const m = JSON.parse($.NSProcessInfo.processInfo.environment.objectForKey("OFFICELLM_JSON").js);
const at = Math.max(0, m.versions.findIndex((v) => v.version === m.latest));
const hit = m.versions.slice(at).find((v) => v.files && v.files["macos-aarch64"]);
hit ? [hit.version, hit.files["macos-aarch64"].url, hit.files["macos-aarch64"].sha256].join(" ") : "";
') || die "could not read $MANIFEST"
[ -n "$info" ] || die "no macOS build is listed yet."

version=${info%% *}
rest=${info#* }
url=${rest%% *}
sum=${rest#* }

tmp=$(mktemp -d)
mnt="$tmp/mnt"
cleanup() {
  [ -d "$mnt" ] && /usr/bin/hdiutil detach "$mnt" -quiet >/dev/null 2>&1 || true
  rm -rf "$tmp"
}
trap cleanup EXIT INT TERM

say "OfficeLLM: downloading $version..."
curl -fL --progress-bar -o "$tmp/OfficeLLM.dmg" "$url" || die "download failed"

if [ -n "$sum" ]; then
  got=$(/usr/bin/shasum -a 256 "$tmp/OfficeLLM.dmg" | cut -d' ' -f1)
  [ "$got" = "$sum" ] || die "checksum mismatch, the download is damaged. Please try again."
fi

mkdir -p "$mnt"
/usr/bin/hdiutil attach "$tmp/OfficeLLM.dmg" -nobrowse -readonly -noautoopen -mountpoint "$mnt" -quiet || die "could not open the disk image"
[ -d "$mnt/OfficeLLM.app" ] || die "the disk image has no OfficeLLM.app"

[ "$APP" = "/Applications/OfficeLLM.app" ] && { /usr/bin/osascript -e 'tell application "OfficeLLM" to quit' >/dev/null 2>&1 || true; }

sudo=""
if [ ! -w "$DIR" ] || { [ -e "$APP" ] && [ ! -w "$APP" ]; }; then
  say "OfficeLLM: administrator password needed to write to $DIR"
  sudo="sudo"
fi

say "OfficeLLM: installing to $APP..."
$sudo rm -rf "$APP"
$sudo /usr/bin/ditto "$mnt/OfficeLLM.app" "$APP"
$sudo /usr/bin/xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true

if [ "$APP" = "/Applications/OfficeLLM.app" ]; then
  say "OfficeLLM $version installed. Opening..."
  /usr/bin/open "$APP" || true
else
  say "OfficeLLM $version installed to $APP."
fi
