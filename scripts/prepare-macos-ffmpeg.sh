#!/bin/bash
set -euo pipefail

readonly FFMPEG_VERSION="9.0.1"
readonly FFMPEG_SHA256="cf38e0e28c7e5605942c4a77755349b0145804a397af37eb1fb4c77cb237f635"
readonly TARGET="${1:-}"

case "$TARGET" in
  aarch64-apple-darwin)
    expected_arch="arm64"
    ;;
  x86_64-apple-darwin)
    expected_arch="x86_64"
    ;;
  *)
    echo "usage: $0 <aarch64-apple-darwin|x86_64-apple-darwin>" >&2
    exit 2
    ;;
esac

host_arch="$(uname -m)"
if [[ "$host_arch" != "$expected_arch" ]]; then
  echo "FFmpeg must be built natively: target=$expected_arch host=$host_arch" >&2
  exit 1
fi

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
work_dir="$(mktemp -d "${TMPDIR:-/tmp}/kelios-ffmpeg.XXXXXX")"
trap 'rm -rf "$work_dir"' EXIT

archive="$work_dir/ffmpeg.tar.xz"
source_dir="$work_dir/ffmpeg-$FFMPEG_VERSION"
install_dir="$work_dir/install"
url="https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"

curl --fail --location --retry 5 --retry-all-errors --retry-delay 2 \
  --proto '=https' --tlsv1.2 "$url" --output "$archive"
actual_sha256="$(shasum -a 256 "$archive" | awk '{print $1}')"
if [[ "$actual_sha256" != "$FFMPEG_SHA256" ]]; then
  echo "FFmpeg source checksum mismatch" >&2
  exit 1
fi

tar -xf "$archive" -C "$work_dir"
cd "$source_dir"
./configure \
  --prefix="$install_dir" \
  --disable-everything \
  --disable-shared \
  --enable-static \
  --disable-debug \
  --disable-doc \
  --disable-network \
  --disable-autodetect \
  --disable-ffplay \
  --disable-ffprobe \
  --enable-ffmpeg \
  --enable-audiotoolbox \
  --enable-videotoolbox \
  --enable-indev=lavfi \
  --enable-protocol=file,pipe \
  --enable-demuxer=rawvideo,matroska,pcm_f32le \
  --enable-muxer=matroska,mov,mp4,null \
  --enable-decoder=pcm_f32le,rawvideo,wrapped_avframe \
  --enable-encoder=aac,h264_videotoolbox \
  --enable-filter=color,scale,pad,apad,aresample,aformat,format \
  --enable-bsf=h264_metadata \
  --enable-parser=h264

make -s -j"$(sysctl -n hw.logicalcpu)"
make -s install

destination_dir="$repo_root/src-tauri/binaries"
destination="$destination_dir/ffmpeg-$TARGET"
mkdir -p "$destination_dir" "$repo_root/src-tauri/resources/licenses"
if [[ -e "$destination" ]]; then
  chmod u+w "$destination"
fi
cp "$install_dir/bin/ffmpeg" "$destination"
chmod 755 "$destination"
cp COPYING.LGPLv2.1 "$repo_root/src-tauri/resources/licenses/FFmpeg-macOS-LGPL-2.1.txt"

file "$destination" | grep -q "Mach-O 64-bit executable $expected_arch"
non_system_dependencies="$(
  otool -L "$destination" \
    | awk 'NR > 1 { print $1 }' \
    | grep -Ev '^(/System/Library/|/usr/lib/)' || true
)"
if [[ -n "$non_system_dependencies" ]]; then
  echo "FFmpeg contains non-system dynamic-library dependencies:" >&2
  echo "$non_system_dependencies" >&2
  exit 1
fi
"$destination" -hide_banner -encoders > "$work_dir/encoders.txt" 2>/dev/null
"$destination" -hide_banner -filters > "$work_dir/filters.txt" 2>/dev/null
grep -q h264_videotoolbox "$work_dir/encoders.txt"
grep -q ' color ' "$work_dir/filters.txt"

# Keep corresponding source and the exact recipe rather than deleting the
# only verified source download with the temporary build directory. Release
# CI publishes this archive alongside the matching DMG.
"$destination" -hide_banner -L > "$work_dir/ffmpeg-license.txt" 2>&1
grep -q 'GNU Lesser General Public License' "$work_dir/ffmpeg-license.txt"
"$destination" -hide_banner -buildconf > "$work_dir/ffmpeg-buildconf.txt" 2>&1
source_bundle_dir="$work_dir/corresponding-source"
mkdir -p "$source_bundle_dir" "$repo_root/target/ffmpeg-source"
cp "$archive" "$source_bundle_dir/ffmpeg-$FFMPEG_VERSION.tar.xz"
cp "$repo_root/scripts/prepare-macos-ffmpeg.sh" "$source_bundle_dir/prepare-macos-ffmpeg.sh"
cp COPYING.LGPLv2.1 "$source_bundle_dir/FFmpeg-macOS-LGPL-2.1.txt"
cp "$work_dir/ffmpeg-license.txt" "$work_dir/ffmpeg-buildconf.txt" "$source_bundle_dir/"
shasum -a 256 "$destination" | awk '{print $1}' > "$source_bundle_dir/FFmpeg-unsigned-binary-SHA256.txt"
(
  cd "$source_bundle_dir"
  shasum -a 256 "ffmpeg-$FFMPEG_VERSION.tar.xz" prepare-macos-ffmpeg.sh \
    FFmpeg-macOS-LGPL-2.1.txt ffmpeg-license.txt ffmpeg-buildconf.txt \
    FFmpeg-unsigned-binary-SHA256.txt > SHA256SUMS.txt
)
tar -czf "$repo_root/target/ffmpeg-source/ffmpeg-$FFMPEG_VERSION-$TARGET-source.tar.gz" \
  -C "$source_bundle_dir" .

# Exercise the same raw-frame encode, MKV input, AAC audio mux, and MP4
# fast-start paths used by kelios. Listing a codec is not enough to prove that
# all of its dependent demuxers, decoders, filters, and bitstream filters work.
smoke_dir="$work_dir/smoke"
mkdir -p "$smoke_dir"
dd if=/dev/zero of="$smoke_dir/video.bgra" bs=262140 count=2 status=none
"$destination" -hide_banner -v error -y \
  -f rawvideo -pixel_format bgra -video_size 257x255 -framerate 30 \
  -i "$smoke_dir/video.bgra" \
  -c:v h264_videotoolbox -realtime true -allow_sw 1 -b:v 12M \
  -vf 'pad=ceil(iw/2)*2:ceil(ih/2)*2' -pix_fmt yuv420p \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv \
  -bsf:v 'h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0' \
  -g 60 "$smoke_dir/video.mkv"
dd if=/dev/zero of="$smoke_dir/audio.f32le" bs=7680 count=5 status=none
"$destination" -hide_banner -v error -y \
  -i "$smoke_dir/video.mkv" \
  -f f32le -ar 48000 -ac 2 -i "$smoke_dir/audio.f32le" \
  -c:v copy -c:a aac -b:a 160k -af apad -shortest \
  -movflags +faststart "$smoke_dir/final.mp4"
test "$(stat -f %z "$smoke_dir/final.mp4")" -gt 1024
test "$(dd if="$smoke_dir/final.mp4" bs=1 skip=4 count=4 status=none)" = "ftyp"

echo "Prepared portable FFmpeg $FFMPEG_VERSION at $destination"
