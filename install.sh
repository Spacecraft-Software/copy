#!/bin/bash
set -e
# copy + move installer script
# Usage: curl -fsSL https://raw.githubusercontent.com/Spacecraft-Software/copy/spacecraft/install.sh | bash

REPO="Spacecraft-Software/copy"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
BINARIES="copy move"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

info() {
    echo -e "${GREEN}[INFO]${NC} $1"
}

warn() {
    echo -e "${YELLOW}[WARN]${NC} $1"
}

error() {
    echo -e "${RED}[ERROR]${NC} $1" >&2
    exit 1
}

# Detect platform
detect_platform() {
    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"

    case "$os" in
        Linux)
            case "$arch" in
                x86_64) echo "linux-x86_64-musl" ;;
                aarch64|arm64) echo "linux-aarch64-musl" ;;
                armv7l) echo "linux-armv7-musl" ;;
                *) error "Unsupported architecture: $arch" ;;
            esac
            ;;
        Darwin)
            case "$arch" in
                x86_64) echo "macos-x86_64" ;;
                arm64) echo "macos-aarch64" ;;
                *) error "Unsupported architecture: $arch" ;;
            esac
            ;;
        *)
            error "No programs for $os. With Rust: cargo install --locked --git https://github.com/$REPO copy"
            ;;
    esac
}

# Get the tag of the latest release, such as copy-v0.3.0
get_latest_tag() {
    local api_url="https://api.github.com/repos/$REPO/releases/latest"
    fetch "$api_url" "$tmp_dir/latest.json"
    sed -nE 's/.*"tag_name": *"([^"]+)".*/\1/p' "$tmp_dir/latest.json" | head -n 1
}

# Check the files listed on standard input; macOS may have shasum only
check_sums() {
    if command -v sha256sum &> /dev/null; then
        sha256sum -c -
    else
        shasum -a 256 -c -
    fi
}

# Download $1 to the file $2
fetch() {
    if command -v curl &> /dev/null; then
        curl -fsSL "$1" -o "$2" || error "Failed to download: $1"
    elif command -v wget &> /dev/null; then
        wget -q "$1" -O "$2" || error "Failed to download: $1"
    else
        error "Neither curl nor wget found. Please install one of them."
    fi
}

# Download and install
install_binaries() {
    local platform tag name url bin

    platform=$(detect_platform)
    info "Detected platform: $platform"

    tmp_dir=$(mktemp -d)
    trap 'rm -rf "$tmp_dir"' EXIT

    tag=$(get_latest_tag)
    if [ -z "$tag" ]; then
        error "Failed to get the latest release"
    fi
    info "Latest release: $tag"

    name="copy-$platform"
    url="https://github.com/$REPO/releases/download/$tag"
    info "Downloading $url/$name.tar.gz"
    fetch "$url/SHA256SUMS" "$tmp_dir/SHA256SUMS"
    fetch "$url/$name.tar.gz" "$tmp_dir/$name.tar.gz"
    (cd "$tmp_dir" && grep "  $name.tar.gz\$" SHA256SUMS | check_sums > /dev/null) ||
        error "The checksum of $name.tar.gz is wrong. Nothing was installed."
    tar xzf "$tmp_dir/$name.tar.gz" -C "$tmp_dir"
    mkdir -p "$INSTALL_DIR"

    # Only now, so that a missing file leaves the old programs in place.
    for bin in $BINARIES; do
        install -m 755 "$tmp_dir/$name/$bin" "$INSTALL_DIR/$bin"
        info "✓ $bin installed to $INSTALL_DIR/$bin"
    done

    # Check if in PATH
    if ! echo "$PATH" | grep -q "$INSTALL_DIR"; then
        warn "$INSTALL_DIR is not in your PATH"
        warn "Add this to your ~/.bashrc or ~/.zshrc:"
        echo ""
        echo "    export PATH=\"\$PATH:$INSTALL_DIR\""
        echo ""
    fi

    # Verify installation
    if "$INSTALL_DIR/copy" --version &> /dev/null && "$INSTALL_DIR/move" --version &> /dev/null; then
        info "Installation verified successfully!"
        "$INSTALL_DIR/copy" --version
        "$INSTALL_DIR/move" --version
    else
        warn "Installation completed but verification failed"
    fi
}

# Main
main() {
    echo "╔═══════════════════════════════════╗"
    echo "║   copy & move file utilities      ║"
    echo "╚═══════════════════════════════════╝"
    echo ""

    install_binaries

    echo ""
    echo "To get started, run: copy --help  or  move --help"
}

main
