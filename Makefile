# School of Voice — build, bundle, sign, run.
#
# `make run` launches through LaunchServices so macOS checks the microphone grant against the
# bundle, not the terminal. Signing uses the stable self-signed identity
# "School of Voice Local Signing" (make cert, once); never ad-hoc.

SHELL := /bin/bash
export PATH := $(HOME)/.cargo/bin:$(PATH)

CARGO := nice -n 18 cargo
APP   := target/School of Voice.app

.PHONY: build bundle cert sign run install check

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

## check: cargo test + clippy -D warnings
check:
	$(CARGO) test --workspace
	$(CARGO) clippy --workspace --all-targets -- -D warnings
