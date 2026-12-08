#!/usr/bin/env bash
# Build Pontoon and install it into ~/.local/bin (or PONTOON_BIN_DIR).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${PONTOON_BIN_DIR:-$HOME/.local/bin}"
TARGET="$BIN_DIR/pontoon"

if [ -t 1 ]; then
  CYAN='\033[36m'; GREEN='\033[32m'; YELLOW='\033[33m'; DIM='\033[2m'; RESET='\033[0m'
else
  CYAN=''; GREEN=''; YELLOW=''; DIM=''; RESET=''
fi

step() { printf "${CYAN}▸${RESET} %s\n" "$1"; }
warn() { printf "${YELLOW}!${RESET} %s\n" "$1"; }

step "building pontoon (release)"
cargo build --release --manifest-path "$ROOT/Cargo.toml"

step "installing to $TARGET"
mkdir -p "$BIN_DIR"
install -m 755 "$ROOT/target/release/pontoon" "$TARGET"

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) warn "$BIN_DIR is not in PATH; add it to your shell profile" ;;
esac

printf "\n${GREEN}✓ installation complete${RESET}\n\n"
printf "  binary   %s\n" "$TARGET"
printf "  version  %s\n" "$("$TARGET" --version)"
printf "\n"
printf "  run ${CYAN}pontoon${RESET} to open the chat UI.\n"
printf "  ${DIM}first run starts the local daemon on http://127.0.0.1:8790${RESET}\n"