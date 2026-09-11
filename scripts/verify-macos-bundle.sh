#!/bin/bash
set -euo pipefail

readonly APP_PATH="${1:-}"
if [[ -z "$APP_PATH" || ! -d "$APP_PATH" ]]; then
  echo "usage: $0 <path-to-kelios.app>" >&2
  exit 2
fi

readonly APP_BINARY="$APP_PATH/Contents/MacOS/kelios"
readonly FFMPEG_BINARY="$APP_PATH/Contents/MacOS/ffmpeg"

codesign --verify --deep --strict --verbose=2 "$APP_PATH"
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP_PATH/Contents/Info.plist")" = "com.s4lud.kelios"
test -x "$APP_BINARY"
test -x "$FFMPEG_BINARY"

non_system_dependencies="$(
  otool -L "$FFMPEG_BINARY" \
    | awk 'NR > 1 { print $1 }' \
    | grep -Ev '^(/System/Library/|/usr/lib/)' || true
)"
if [[ -n "$non_system_dependencies" ]]; then
  echo "Bundled FFmpeg refers to non-system libraries:" >&2
  echo "$non_system_dependencies" >&2
  exit 1
fi

encoder_list="$(mktemp "${TMPDIR:-/tmp}/kelios-encoders.XXXXXX")"
trap 'rm -f "$encoder_list"' EXIT
"$FFMPEG_BINARY" -hide_banner -encoders > "$encoder_list" 2>/dev/null
grep -q h264_videotoolbox "$encoder_list"
echo "Verified portable macOS bundle: $APP_PATH"
