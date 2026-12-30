# ─── Build ──────────────────────────────────────────────────────────

# Build all workspace crates
build:
    cargo build --workspace

# Build with release optimizations
build-release:
    cargo build --workspace --release

# ─── Package & Deploy ────────────────────────────────────────────────

# Local/offline fallback: bump version, tag, and package the Linux musl release.
# The GitHub Actions "Release" workflow (.github/workflows/release.yml) is the
# canonical release path — use `just release` only when you cannot run CI.
release:
    cog bump --auto
    just package x86_64-unknown-linux-musl

# Build and package all binaries + templates into a release tarball
package target="":
    chmod +x scripts/package.sh scripts/install.sh
    ./scripts/package.sh {{ if target == "" { "" } else { "-t " + target } }}

# Deploy the packaged release to a remote VPS
deploy host port="22" *args="":
    chmod +x scripts/deploy.sh scripts/package.sh scripts/install.sh
    ./scripts/deploy.sh {{ host }} {{ port }} {{ args }}

# Deploy the packaged release to a remote VPS using Ansible (loads connection details from .env)
deploy-ansible *args="":
    ansible-playbook ansible/deploy.yml {{ args }}

# ─── Server ─────────────────────────────────────────────────────────

# Run the MUD server (default port 4000)
server port="4000":
    cargo run -p oxide-bin -- --port {{ port }}

# Run spade (offline builder mode)
spade *args="":
    cargo run -p spade -- {{ args }}

# Run the MCP world-building server (stdio transport, pre-built binary)
mcp content_path="content":
    cargo build -p oxide-mcp -q
    ./target/debug/oxide-mcp "{{ content_path }}"

# Build and install oxide-mcp to ~/.cargo/bin/oxide-mcp (optional git tag/ref, e.g. `just install-mcp 0.16.1`)
install-mcp version="":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -z "{{ version }}" ]; then
        cargo install --path mcp --locked --force
    else
        ref="{{ version }}"
        if ! git rev-parse --verify "${ref}^{commit}" >/dev/null 2>&1; then
            stripped="${ref#v}"
            if git rev-parse --verify "${stripped}^{commit}" >/dev/null 2>&1; then
                ref="$stripped"
            else
                echo "Error: git ref '{{ version }}' not found (recent tags: $(git tag --sort=-v:refname | head -n 5 | tr '\n' ' '))" >&2
                exit 1
            fi
        fi
        sha=$(git rev-parse "${ref}^{commit}")
        echo "Installing oxide-mcp from git ref '${ref}' (${sha:0:7})..."
        cargo install --git "file://$(pwd)" --rev "$sha" --locked --force oxide-mcp
    fi

# Migrate content/*.toml and server.toml to current format_version (dry-run by default; pass --write to apply)
migrate-content *args="":
    cargo run -p oxide-bin -- --migrate-content {{ args }}

# ─── Connect ────────────────────────────────────────────────────────

# Connect via tintin++ (auto-loads oxide.tin if present)
connect addr="127.0.0.1" port="4000":
    test -f oxide.tin && tt++ -r oxide.tin || tt++ -r /dev/null {{ addr }} {{ port }}

# Connect via raw telnet (fallback)
connect-raw addr="127.0.0.1" port="4000":
    telnet {{ addr }} {{ port }}

# Install tintin++ (macOS)
install-tintin:
    @if command -v brew > /dev/null 2>&1; then \
        brew install tintin; \
    elif command -v apt > /dev/null 2>&1; then \
        sudo apt install -y tintin++; \
    else \
        echo "Unsupported platform. Install tintin++ manually: https://tintin.mudhalla.net/"; \
        exit 1; \
    fi

# ─── Lint & Format ──────────────────────────────────────────────────

# Run clippy on the entire workspace
lint:
    cargo clippy --workspace -- -D warnings

# Format all Rust source and Markdown files
fmt:
    cargo fmt --all
    dprint fmt

# Check formatting without modifying files
fmt-check:
    cargo fmt --all --check
    dprint check

# Run static security verification (cargo-ward) against the committed baseline
ward:
    cargo ward --baseline ward-baseline.json --quiet

# Regenerate the cargo-ward baseline snapshot after triaging findings
ward-baseline:
    cargo ward --write-baseline ward-baseline.json

# ─── Test ───────────────────────────────────────────────────────────

# Run all workspace tests
test:
    cargo test --workspace

# Run tests only for crates with staged source changes
test-staged *files:
    #!/usr/bin/env bash
    set -euo pipefail
    dirs=""
    for f in {{ files }}; do
        case "$f" in
            */src/*.rs|*/Cargo.toml)
                dir=$(echo "$f" | cut -d'/' -f1)
                dirs="$dirs $dir"
                ;;
        esac
    done
    dirs=$(echo "$dirs" | tr ' ' '\n' | sort -u | grep -v '^$' || true)
    if [ -z "$dirs" ]; then
        echo "No Rust files staged, skipping tests."
        exit 0
    fi
    for dir in $dirs; do
        pkg=$(grep '^name' "$dir/Cargo.toml" | head -1 | sed 's/name = "\(.*\)"/\1/')
        echo "Testing crate: $pkg"
        cargo test -p "$pkg" || exit 1
    done

# ─── DB ─────────────────────────────────────────────────────────────

# Remove local database file(s)
db-clean:
    rm -f data/mud.db data/mud.db-shm data/mud.db-wal *.db *.db-shm *.db-wal

# ─── Clean ──────────────────────────────────────────────────────────

# Remove build artifacts
clean:
    cargo clean

# ─── Tools ──────────────────────────────────────────────────────────

# Install development tooling (cargo-watch, cargo-ward, lefthook, cocogitto, dprint)
install-tools:
    cargo install cargo-watch cargo-ward
    brew install lefthook cocogitto dprint
    lefthook install

# ─── Watch ──────────────────────────────────────────────────────────

# Auto-rebuild on source changes (requires cargo-watch)
watch:
    cargo watch -x check -x clippy

# ─── CI Check (runs everything CI would) ────────────────────────────

ci-check:
    cargo fmt --all --check
    cargo clippy --workspace -- -D warnings
    cargo test --workspace

# ─── Conventional Commits ─────────────────────────────────────────────

# Lint a commit message against conventional commits spec
lint-commit file:
    cog verify --file {{ file }}

# Generate CHANGELOG.md from git tags
changelog:
    cog changelog

# Auto-bump version based on commit history + generate changelog
bump:
    cog bump --auto

# ─── Default ────────────────────────────────────────────────────────

default: build
