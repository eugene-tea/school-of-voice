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

.PHONY: build bundle cert sign run install check test-capture icon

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

## icon: draw the app icon (app/macos/src/icon.rs) and make packaging/AppIcon.icns of it;
##       run after the drawing changed, and commit the file
icon:
	rm -rf target/AppIcon.iconset
	$(CARGO) run -q -p school-of-voice -- icon target/AppIcon.iconset
	iconutil -c icns target/AppIcon.iconset -o packaging/AppIcon.icns
	@echo "Wrote packaging/AppIcon.icns"

## check: cargo test + clippy -D warnings
check:
	$(CARGO) test --workspace
	$(CARGO) clippy --workspace --all-targets -- -D warnings
