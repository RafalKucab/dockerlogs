#!/bin/sh
# Installs dockerlogs from a GitHub release on macOS or Linux, using curl or wget.
#
#   curl -fsSL https://raw.githubusercontent.com/RafalKucab/dockerlogs/main/install.sh | sh
#
# Environment:
#   VERSION      release to install, e.g. v0.0.2 (default: the latest release)
#   INSTALL_DIR  where to put the binary (default: /usr/local/bin if writable, else ~/.local/bin)
set -eu

fail() {
    echo "install.sh: $*" >&2
    exit 1
}

has() {
    command -v "$1" >/dev/null 2>&1
}

# download URL FILE, with curl or else wget
download() {
    if has curl; then
        curl -fsSL "$1" -o "$2"
    else
        wget -q -O "$2" "$1"
    fi
}

# prints the URL that URL redirects to
redirect_target() {
    if has curl; then
        curl -fsSLI -o /dev/null -w '%{url_effective}' "$1"
    else
        wget -S --spider "$1" 2>&1 | sed -n 's/^ *[Ll]ocation: *\([^ ]*\).*/\1/p' | tail -n 1 | tr -d '\r'
    fi
}

# everything runs from here, called on the last line, so a download cut off midway runs nothing
main() {
    REPO="RafalKucab/dockerlogs"

    has curl || has wget || fail "curl or wget is required"
    has tar || fail "tar is required"

    case "$(uname -s)" in
        Darwin) os="apple-darwin" ;;
        Linux) os="unknown-linux-gnu" ;;
        *) fail "unsupported system $(uname -s); on Windows download the zip from https://github.com/$REPO/releases" ;;
    esac

    case "$(uname -m)" in
        x86_64 | amd64) arch="x86_64" ;;
        arm64 | aarch64) arch="aarch64" ;;
        *) fail "unsupported architecture $(uname -m)" ;;
    esac

    target="$arch-$os"

    if [ -z "${VERSION:-}" ]; then
        # github redirects /releases/latest to /releases/tag/<version>
        latest=$(redirect_target "https://github.com/$REPO/releases/latest") ||
            fail "could not find the latest release"
        VERSION="${latest##*/}"
        case "$VERSION" in
            v*) ;;
            *) fail "could not find the latest release (got $latest)" ;;
        esac
    fi

    if [ -z "${INSTALL_DIR:-}" ]; then
        if [ -w /usr/local/bin ]; then
            INSTALL_DIR="/usr/local/bin"
        else
            INSTALL_DIR="$HOME/.local/bin"
        fi
    fi

    name="dockerlogs-$VERSION-$target"
    url="https://github.com/$REPO/releases/download/$VERSION/$name.tar.gz"

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT

    echo "Downloading dockerlogs $VERSION for $target"
    download "$url" "$tmp/$name.tar.gz" || fail "download failed: $url"
    tar -xzf "$tmp/$name.tar.gz" -C "$tmp"

    mkdir -p "$INSTALL_DIR"
    mv "$tmp/$name/dockerlogs" "$INSTALL_DIR/dockerlogs"
    chmod +x "$INSTALL_DIR/dockerlogs"
    echo "Installed $INSTALL_DIR/dockerlogs"

    case ":$PATH:" in
        *":$INSTALL_DIR:"*) ;;
        *) echo "Note: $INSTALL_DIR is not on your PATH, add it to run dockerlogs" ;;
    esac

    has docker-compose || echo "Note: dockerlogs needs docker-compose on your PATH"
}

main "$@"
