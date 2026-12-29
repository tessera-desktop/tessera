# Standard GNU / DESTDIR staging interface for distribution packagers (ADR-0311).
#
# Build default binaries first with Cargo:
#   cargo build --locked --release
#
# Stage into a package root (DESTDIR is required; never writes into `/` or `~/.local`):
#   make install DESTDIR="$pkgdir" PREFIX=/usr SYSCONFDIR=/etc
#
# Stage only data files and LICENSE (no compiled binaries required):
#   make install-data DESTDIR="$(mktemp -d)" PREFIX=/usr SYSCONFDIR=/etc
#
# Packager overrides:
#   CARGO_TARGET_DIR=/path/to/target  (honored automatically by default BIN_DIR)
#   COMPONENTS=core,agent             (default; all selects both)

DESTDIR ?=
PREFIX ?= /usr
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
SYSCONFDIR ?= /etc
SYSTEMD_USER_UNIT_DIR ?= $(PREFIX)/lib/systemd/user
SYSTEMD_SYSTEM_UNIT_DIR ?= $(PREFIX)/lib/systemd/system
BIN_DIR ?= $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR)/release,target/release)
COMPONENTS ?= core,agent

INSTALL ?= install

CORE_BINS := \
	tessera \
	tessera-auth \
	tessera-idle \
	tessera-lock \
	tessera-settings \
	tessera-shell \
	tessera-networkd \
	tessera-bluetoothd

AGENT_BINS := \
	tessera-mcp \
	tessera-nora

comma := ,
REQUESTED := $(subst $(comma), ,$(COMPONENTS))
SELECTED := $(if $(filter all,$(REQUESTED)),core agent,$(REQUESTED))
BINS := $(if $(filter core,$(SELECTED)),$(CORE_BINS)) \
        $(if $(filter agent,$(SELECTED)),$(AGENT_BINS))

export DESTDIR PREFIX BINDIR DATADIR SYSCONFDIR SYSTEMD_USER_UNIT_DIR SYSTEMD_SYSTEM_UNIT_DIR BIN_DIR

.PHONY: help check-destdir check-components install install-data

help:
	@echo "Tessera distribution staging targets (ADR-0311):"
	@echo "  make install DESTDIR=<dir> [PREFIX=/usr] [SYSCONFDIR=/etc] [BIN_DIR=target/release] [COMPONENTS=core,agent]"
	@echo "  make install-data DESTDIR=<dir> [PREFIX=/usr] [SYSCONFDIR=/etc]"

check-destdir:
	@set -e; \
	test -n "$$DESTDIR" || { echo "error: DESTDIR is required" >&2; exit 1; }; \
	dest=$$(realpath -m -- "$$DESTDIR"); \
	if [ "$$dest" = / ]; then echo "error: refusing to stage into /" >&2; exit 1; fi; \
	if [ -n "$$HOME" ]; then \
		home=$$(realpath -m -- "$$HOME"); \
		local_dir=$$(realpath -m -- "$$HOME/.local"); \
		case "$$dest" in "$$home"|"$$local_dir"|"$$local_dir"/*) \
			echo "error: refusing to stage into $$dest" >&2; exit 1 ;; \
		esac; \
	fi

check-components:
	$(if $(strip $(REQUESTED)),,$(error COMPONENTS must select at least one component))
	$(if $(filter-out core agent all,$(REQUESTED)),$(error unknown component in COMPONENTS=$(COMPONENTS)))

# Check the full path, including existing symlinks below the package root.
# -T prevents a directory from silently changing the installed file name.
install install-data: check-destdir check-components
	@set -e; \
	root=$$(realpath -m -- "$$DESTDIR"); \
	stage() { \
		case "$$3" in */../*) echo "error: parent traversal in $$3" >&2; exit 1 ;; \
			/*) ;; *) echo "error: expected absolute install path: $$3" >&2; exit 1 ;; esac; \
		path=$$(realpath -m -- "$$root$$3"); \
		case "$$path" in "$$root"/*) ;; *) echo "error: $$3 escapes DESTDIR" >&2; exit 1 ;; esac; \
		if [ "$$path" != "$$(realpath -ms -- "$$root$$3")" ]; then \
			echo "error: symlink in package path $$3" >&2; exit 1; \
		fi; \
		$(INSTALL) -DT -m "$$1" -- "$$2" "$$path"; \
	}; \
	if [ "$@" = install ]; then \
		for bin in $(BINS); do \
			test -f "$$BIN_DIR/$$bin" || { echo "error: missing binary $$BIN_DIR/$$bin" >&2; exit 1; }; \
		done; \
		for bin in $(BINS); do stage 755 "$$BIN_DIR/$$bin" "$$BINDIR/$$bin"; done; \
	fi; \
	if [ -n "$(filter core,$(SELECTED))" ]; then \
		stage 755 data/bin/tessera-session "$$BINDIR/tessera-session"; \
		tmp=$$(mktemp); \
		trap 'rm -f "$$tmp"' EXIT; \
		escape() { printf '%s\n' "$$1" | sed 's/[\\&|]/\\&/g'; }; \
		bindir=$$(escape "$$BINDIR"); systemdir=$$(escape "$$SYSTEMD_SYSTEM_UNIT_DIR"); \
		sed -e "s|@bindir@|$$bindir|g" -e "s|@systemdsystemunitdir@|$$systemdir|g" \
			data/systemd/user/tessera.service.in > "$$tmp"; \
		stage 644 "$$tmp" "$$SYSTEMD_USER_UNIT_DIR/tessera.service"; \
		for file in tessera-shutdown.target session.slice.d/50-tessera-compositor.conf; do \
			stage 644 "data/systemd/user/$$file" "$$SYSTEMD_USER_UNIT_DIR/$$file"; \
		done; \
		for file in user.slice.d/50-tessera-compositor-memory.conf user-.slice.d/50-tessera-compositor-memory.conf user@.service.d/50-tessera-compositor-limits.conf; do \
			stage 644 "data/systemd/system/$$file" "$$SYSTEMD_SYSTEM_UNIT_DIR/$$file"; \
		done; \
		for file in applications/com.hihusky.Tessera.Settings.desktop icons/hicolor/scalable/apps/com.hihusky.Tessera.Settings.svg; do \
			stage 644 "data/$$file" "$$DATADIR/$$file"; \
		done; \
		stage 644 data/pam/tessera-lock "$$SYSCONFDIR/pam.d/tessera-lock"; \
		stage 644 LICENSE "$$DATADIR/licenses/tessera/LICENSE"; \
	fi
