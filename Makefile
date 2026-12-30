# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
#   make                  build
#   make restic           get restic's source and build it (needs go; only once)
#   make test             unit tests
#   make selftest         does it work on this PC? (changes nothing)
#   sudo make install     install (the RPM uses this too)
#   sudo make uninstall
#
# The helper and its polkit policy name each other by full path, so libexec is fixed.
# Only the RPM saves settings around updates: that's rpm's own trigger.

PREFIX  ?= /usr
LIBEXEC := /usr/libexec
ID      := io.github.the_cate_tech.PhosphorRewind
OUT     := target/release
SIZES   := 16 24 32 48 64 128 256 512
CARGO_FLAGS ?= --locked

.PHONY: all restic test selftest licenses install uninstall tarballs clean

all:
	cargo build --release $(CARGO_FLAGS)

restic: $(OUT)/restic
$(OUT)/restic:
	test -d third_party/restic || bash build-aux/restic.sh
	mkdir -p $(OUT)
	cd third_party/restic && CGO_ENABLED=0 GOTOOLCHAIN=local GOPROXY=off GOFLAGS=-mod=vendor \
	    go build -trimpath -tags disable_grpc_modules -ldflags "-s -w" -o $(abspath $(OUT))/restic ./cmd/restic

test:
	cargo test --workspace $(CARGO_FLAGS)

selftest: all
	$(OUT)/phosphor-rewind --selftest

licenses:
	bash build-aux/gen-third-party.sh

install:
	install -Dm755 $(OUT)/phosphor-rewind $(DESTDIR)$(PREFIX)/bin/phosphor-rewind
	install -Dm755 $(OUT)/phosphor-rewind-window $(DESTDIR)$(LIBEXEC)/phosphor-rewind-window
	install -Dm755 $(OUT)/phosphor-rewind-helper $(DESTDIR)$(LIBEXEC)/phosphor-rewind-helper
	if test -f $(OUT)/restic; then install -Dm755 $(OUT)/restic $(DESTDIR)$(LIBEXEC)/phosphor-rewind/restic; fi
	install -Dm644 data/$(ID).policy $(DESTDIR)/usr/share/polkit-1/actions/$(ID).policy
	install -Dm644 data/$(ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(ID).desktop
	install -Dm644 data/$(ID).metainfo.xml $(DESTDIR)$(PREFIX)/share/metainfo/$(ID).metainfo.xml
	install -Dm644 data/phosphor-rewind.tools.json $(DESTDIR)/usr/share/phosphor/tools/phosphor-rewind.json
	for u in path timer service; do install -Dm644 data/phosphor-rewind-keep.$$u $(DESTDIR)/usr/lib/systemd/system/phosphor-rewind-keep.$$u; done
	install -Dm644 data/50-phosphor-rewind.preset $(DESTDIR)/usr/lib/systemd/system-preset/50-phosphor-rewind.preset
	install -Dm644 docs/phosphor-rewind.1 $(DESTDIR)$(PREFIX)/share/man/man1/phosphor-rewind.1
	install -Dm644 data/icons/hicolor/scalable/apps/$(ID).svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(ID).svg
	for s in $(SIZES); do install -Dm644 data/icons/hicolor/$${s}x$$s/apps/$(ID).png $(DESTDIR)$(PREFIX)/share/icons/hicolor/$${s}x$$s/apps/$(ID).png; done

uninstall:
	rm -f $(PREFIX)/bin/phosphor-rewind $(LIBEXEC)/phosphor-rewind-window $(LIBEXEC)/phosphor-rewind-helper $(LIBEXEC)/phosphor-rewind/restic
	rm -f /usr/share/polkit-1/actions/$(ID).policy $(PREFIX)/share/applications/$(ID).desktop
	rm -f $(PREFIX)/share/metainfo/$(ID).metainfo.xml $(PREFIX)/share/man/man1/phosphor-rewind.1
	rm -f /usr/lib/systemd/system/phosphor-rewind-keep.* /usr/lib/systemd/system-preset/50-phosphor-rewind.preset
	rm -f /usr/share/phosphor/tools/phosphor-rewind.json
	rm -f $(PREFIX)/share/icons/hicolor/*/apps/$(ID).*

tarballs:
	bash build-aux/make-tarballs.sh

clean:
	rm -rf target dist
