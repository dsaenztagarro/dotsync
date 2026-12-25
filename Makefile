# dotsync developer entrypoints. See https://www.gnu.org/software/make/manual/make.html
#
# Deliberately thin. `cargo build` and `cargo test` are already the shortest
# way to run themselves; what earns a target is an invocation that is easy to
# get wrong: the gate's four checks in CI's order, an install that puts the
# release build where a shell finds it, a release binary built from its tag,
# and the two steps that read a design
# in.

BIN := dotsync

# Where `install` puts the binary. Mirrors the convention the dotfiles repo
# uses for its own compiled helpers.
PREFIX ?= $(or $(XDG_BIN_HOME),$(HOME)/.local/bin)

# The design repository `make design` vendors the token set from.
DS ?= ../dotsync-ds

.PHONY: build install gate release parity design help
.DEFAULT_GOAL := help

build:
	cargo build --release --locked
	@echo "built target/release/$(BIN) ($$(target/release/$(BIN) --version))"

install: build
	@install -d "$(PREFIX)"
	@install -m 0755 target/release/$(BIN) "$(PREFIX)/$(BIN)"
	@echo "installed $(PREFIX)/$(BIN) ($$($(PREFIX)/$(BIN) --version))"

# The ship gate from AGENTS.md, in the order CI runs it. CI calls this target
# rather than restating the checks, so there is one definition of "green".
gate:
	cargo fmt --all -- --check
	cargo clippy --all-targets --locked -- -D warnings
	cargo test --locked
	cargo build --locked

# Publishes the release binary for the tag HEAD sits on, from this machine:
# the macOS gate, then the Apple Silicon build attached to the tag's GitHub
# release (created when missing). Asset names carry no version, so
# releases/latest/download/<name> stays a stable URL. Refuses another
# platform, a dirty tree, an untagged HEAD, a tag not pushed, and a binary
# whose --version is not the tag's.
ASSET := $(BIN)-aarch64-apple-darwin.tar.gz

release:
	@test "$$(uname -sm)" = "Darwin arm64" || { echo "make release builds the Apple Silicon binary: run it on an arm64 Mac" >&2; exit 1; }
	@test -z "$$(git status --porcelain)" || { echo "working tree has changes: the binary must be the tag's bytes" >&2; exit 1; }
	@git describe --exact-match --tags HEAD >/dev/null 2>&1 || { echo "HEAD is not on a tag: check out the release tag first" >&2; exit 1; }
	$(MAKE) gate
	cargo build --release --locked
	@tag=$$(git describe --exact-match --tags HEAD); \
	 target/release/$(BIN) --version | grep -qF "$${tag#v}" || { echo "target/release/$(BIN) --version does not carry $$tag" >&2; exit 1; }; \
	 tar -C target/release -czf target/$(ASSET) $(BIN); \
	 (cd target && shasum -a 256 $(ASSET) > $(ASSET).sha256); \
	 gh release view "$$tag" >/dev/null 2>&1 || gh release create "$$tag" --verify-tag --title "$$tag" --generate-notes; \
	 gh release upload "$$tag" target/$(ASSET) target/$(ASSET).sha256 --clobber; \
	 echo "released $(ASSET) to $$tag"

# The differential harness against an older dotsync, required for a change to
# the plain line output or to what a run writes. Kept out of `gate` because it
# needs an oracle binary: DOTSYNC_ORACLE names it, and defaults to the
# `dotsync` on PATH.
parity:
	script/parity.sh

# Reads a design in: vendors the token set a dotsync-ds checkout generated,
# stamped with the revision it came from, and regenerates the token module.
# A checkout whose dist/ has uncommitted changes is refused, since its
# revision would not describe the bytes; DIRTY=1 vendors it anyway and says
# so in the stamp, for trying a palette before it is committed.
design:
	@test -f "$(DS)/dist/tokens.toml" || { echo "$(DS) is not a dotsync-ds checkout: no dist/tokens.toml" >&2; exit 1; }
	@test -n "$(DIRTY)" || test -z "$$(git -C "$(DS)" status --porcelain -- dist)" || { echo "$(DS)/dist has uncommitted changes: commit them first, or pass DIRTY=1" >&2; exit 1; }
	@echo "previous: $$(sed -n '1s/^# vendored from //p' design/tokens.toml 2>/dev/null | cut -d' ' -f1)"
	@rev="dotsync-ds@$$(git -C "$(DS)" rev-parse HEAD)$$(test -z "$$(git -C "$(DS)" status --porcelain -- dist)" || echo +uncommitted)"; \
	 { echo "# vendored from $$rev — re-vendor with make design, never edit by hand"; cat "$(DS)/dist/tokens.toml"; } > design/tokens.toml; \
	 echo "new:      $$rev"
	UPDATE_TOKENS=1 cargo test --quiet --test tokens
	@if "$(DS)/bin/shots" "$(DS)/pages" "$(DS)/tmp/shots" >/dev/null 2>&1; then \
	   set -e; mkdir -p design/frames; \
	   cp "$(DS)/tmp/shots/diff.dc/09-long-diff.txt" design/frames/changes.txt; \
	   cp "$(DS)/tmp/shots/drift.dc/01-rows.txt" design/frames/drift.txt; \
	   cp "$(DS)/tmp/shots/mappings.dc/01-list.txt" design/frames/mappings.txt; \
	   cp "$(DS)/tmp/shots/config.dc/01-sections.txt" design/frames/config.txt; \
	   echo "frames:   four page grids vendored into design/frames"; \
	 else echo "frames:   kept as they were: $(DS)/bin/shots could not shoot the pages (it needs node and a browser, and every page keeping its contract)"; fi

help:
	@echo "Makefile targets:"
	@echo "* build    - build target/release/$(BIN)"
	@echo "* install  - build and install into \$$PREFIX ($(PREFIX))"
	@echo "* gate     - the full ship gate: fmt, clippy, test, build (what CI runs)"
	@echo "* release  - on a release tag: gate, then attach the Apple Silicon binary to its GitHub release"
	@echo "* parity   - differential harness vs an older dotsync (DOTSYNC_ORACLE)"
	@echo "* design   - vendor the token set from \$$DS ($(DS)) and regenerate the token module"
