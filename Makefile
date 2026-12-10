# School of Voice — build, bundle, sign, run.
#
# `make run` launches through LaunchServices so macOS checks the microphone grant against the
# bundle, not the terminal. Signing uses a stable self-signed identity, never ad-hoc:
# "School of Voice Local Signing" (make cert, once), or one this Mac already has, named in
# local.mk (not in the repo) as `CERT_NAME := <its name>`.

SHELL := /bin/bash
export PATH := $(HOME)/.cargo/bin:$(PATH)

-include local.mk
export CERT_NAME

CARGO := nice -n 18 cargo
APP   := target/School of Voice.app

.PHONY: build bundle cert sign run install check test-capture icon dmg release

## build: cargo build --release
build:
	$(CARGO) build --release -p school-of-voice

## bundle: assemble target/School of Voice.app
bundle: build
	scripts/bundle.sh

## cert: create the local signing identity in the login keychain (once)
cert:
	scripts/make-cert.sh

## sign: codesign the app with the local signing identity
sign: bundle
	scripts/sign.sh "$(APP)"

## run: build, sign, launch through LaunchServices and stream the log (Ctrl-C quits)
run: sign
	scripts/run.sh

## install: copy the signed app to ~/Applications (quit a running copy first)
install: sign
	@case "$(HOME)" in /?*) [ -d "$(HOME)" ] ;; *) false ;; esac || { echo "error: HOME is not a folder: '$(HOME)'" >&2; exit 1; }
	@if pgrep -qf "$(HOME)/Applications/School of Voice.app/Contents/MacOS/school-of-voice"; then echo "error: School of Voice is running from ~/Applications; quit it first." >&2; exit 1; fi
	mkdir -p "$(HOME)/Applications"
	rm -rf "$(HOME)/Applications/School of Voice.app"
	ditto "$(APP)" "$(HOME)/Applications/School of Voice.app"
	@echo "Installed $(HOME)/Applications/School of Voice.app"

## test-capture: a live test of capture through a loopback audio device, with no voice and
##               no room (scripts/test-capture.sh; needs BlackHole and sox, and the app not running)
test-capture: build
	scripts/test-capture.sh

## icon: make the app icon of its drawing (app/macos/src/icon.rs): the layered one the
##       newest macOS draws and the bitmaps older ones read. Needs Xcode 26 or later; run
##       after the drawing changed, and commit what it writes
icon:
	CARGO="$(CARGO)" scripts/icon.sh

## dmg: the installer DMG of the locally signed app, for looking at its window: not for
##      publishing, and so not under a release's name -> target/release/School-of-Voice-local.dmg
dmg: sign
	scripts/dmg.sh "$(APP)" School-of-Voice-local.dmg

## release: Developer ID signed, notarized, stapled DMG (docs/RELEASING.md)
##          make release DEVELOPER_ID="Developer ID Application: …" NOTARY_PROFILE=…   (DRY_RUN=1 to check the flow)
export DEVELOPER_ID NOTARY_PROFILE DRY_RUN
release:
	scripts/release.sh

## check: cargo test + clippy -D warnings
check:
	$(CARGO) test --workspace
	$(CARGO) clippy --workspace --all-targets -- -D warnings
