#!/usr/bin/env bash
# Regenerate the Homebrew formula from a published GitHub release.
# Usage: bump.sh [VERSION] [OUTPUT_PATH]
#   VERSION      release version without the leading v (default: 0.1.0)
#   OUTPUT_PATH  formula path (default: packaging/homebrew/filo.rb)
set -euo pipefail

VERSION="${1:-0.1.0}"
OUT="${2:-packaging/homebrew/filo.rb}"
BASE="https://github.com/itsmylife44/filo/releases/download/v${VERSION}"

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

for asset in filo-macos-aarch64.tar.gz filo-macos-x86_64.tar.gz filo-linux-x86_64.tar.gz; do
  echo "downloading $asset" >&2
  curl -fsSL "$BASE/$asset" -o "$tmp/$asset"
done

ARM_SHA="$(sha256 "$tmp/filo-macos-aarch64.tar.gz")"
INTEL_SHA="$(sha256 "$tmp/filo-macos-x86_64.tar.gz")"
LINUX_SHA="$(sha256 "$tmp/filo-linux-x86_64.tar.gz")"

mkdir -p "$(dirname "$OUT")"
cat > "$OUT" <<EOF
class Filo < Formula
  desc "The thread between your AI agents - local, automatic engineering context"
  homepage "https://github.com/itsmylife44/filo"
  version "${VERSION}"
  license "AGPL-3.0-only"

  on_macos do
    on_arm do
      url "${BASE}/filo-macos-aarch64.tar.gz"
      sha256 "${ARM_SHA}"
    end
    on_intel do
      url "${BASE}/filo-macos-x86_64.tar.gz"
      sha256 "${INTEL_SHA}"
    end
  end

  on_linux do
    on_intel do
      url "${BASE}/filo-linux-x86_64.tar.gz"
      sha256 "${LINUX_SHA}"
    end
  end

  def install
    bin.install "filo"
  end

  test do
    assert_match "filo", shell_output("#{bin}/filo --version")
  end
end
EOF

echo "wrote $OUT (v${VERSION})" >&2
