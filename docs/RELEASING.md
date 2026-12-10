# Releasing School of Voice

The public build is a DMG, signed with a Developer ID and notarized by Apple, published on
GitHub Releases. Every step that publishes something is the maintainer's to run, or runs on
the maintainer's word.

Dev builds are unaffected: `make sign`, `make run` and `make install` keep using the local
self-signed identity (`scripts/sign.sh`).

## One-time setup

1. **Developer ID certificate.** With the Apple Developer account active, open Xcode →
   Settings → Accounts, select the team, Manage Certificates…, **+** → **Developer ID
   Application**. Check that it is in the login keychain:

   ```sh
   security find-identity -v -p codesigning
   # 1) ABCD… "Developer ID Application: Your Name (TEAMID1234)"
   ```

2. **Notary credentials.** Create an app-specific password at account.apple.com (Sign-In and
   Security → App-Specific Passwords), then store a keychain profile for `notarytool`:

   ```sh
   xcrun notarytool store-credentials school-of-voice-notary \
     --apple-id you@example.com --team-id TEAMID1234
   ```

   It asks for the password, which so stays out of the shell's history. A profile stored
   for another app of the same team works as well.

3. **Environment** (on the `make` line, or in a shell profile):

   ```sh
   export DEVELOPER_ID="Developer ID Application: Your Name (TEAMID1234)"   # or its SHA-1
   export NOTARY_PROFILE=school-of-voice-notary
   ```

## Each release

1. Set the version in `Cargo.toml` (`version = "X.Y.Z"`); the bundle and the DMG take it
   from there. Run `make check` (it also updates the version in `Cargo.lock`).
2. In `CHANGELOG.md`, head what was under Unreleased with `## X.Y.Z — YYYY-MM-DD`. That
   section becomes the message of the release's commit on `master`.
3. Commit the bump on `dev`: `Cargo.toml`, `Cargo.lock` and the changelog together.
   `make release` builds only the last commit of `dev`, as committed: it refuses
   uncommitted or untracked files, another commit, a version that is tagged already or
   has no section in the changelog. It builds with `--locked`, which fails on a
   `Cargo.lock` that still names the old version.
4. Optional: `DRY_RUN=1 make release` builds everything except the signing and notary steps,
   which it prints; what a real release refuses, it only warns of. Its DMG holds an
   unsigned app and is named `School-of-Voice-DRY-RUN.dmg`: never publish it.
5. `make release` (or `make release DEVELOPER_ID=… NOTARY_PROFILE=…`):
   - builds and bundles a fresh app, and checks that the binary does not name the home
     folder of the Mac it was built on (an account's name);
   - signs it with the Developer ID: hardened runtime, secure timestamp,
     `packaging/entitlements.plist` (one entitlement, the microphone; the file says why);
   - notarizes the app on its own (a zip of it, `xcrun notarytool submit --keychain-profile …
     --wait`) and staples the ticket to the bundle (`xcrun stapler staple`, then `validate`),
     so Gatekeeper accepts it without reaching Apple;
   - builds `target/release/School-of-Voice.dmg` (`scripts/dmg.sh`, dmgbuild, no Finder
     scripting) around the stapled app and signs it;
   - submits the DMG the same way and staples its ticket too; on any rejection it prints the
     notary log and stops;
   - checks Gatekeeper: `spctl -a -t open --context context:primary-signature -vv` on the DMG
     and `spctl -a -t exec -vv` on the app;
   - copies the DMG to `School-of-Voice-X.Y.Z.dmg` for the archive, and names the commit
     it was built from.

   A release that stops at any of these leaves no DMG behind.
6. Try the DMG on a clean account or Mac: open it, drag the app to Applications, launch, and
   check that no Gatekeeper warning appears and that macOS asks for the microphone.
7. Push `dev`, add the release's commit to `master` (dev's files, the CHANGELOG section as
   the message), push it, and tag that commit (annotated). `dev` must not have moved since
   the DMG was built: `master-commit.sh` says which commit of `dev` it took the files of,
   and it is to be the one `make release` named.

   ```sh
   git push origin dev
   scripts/master-commit.sh release X.Y.Z "X.Y.Z: what a user notices, in a few words"
   git push origin master
   git tag -a vX.Y.Z -m "School of Voice X.Y.Z" refs/heads/master && git push origin vX.Y.Z
   ```

8. Publish (the DMG's name stays `School-of-Voice.dmg` in every release, so
   `https://github.com/eugene-tea/school-of-voice/releases/latest/download/School-of-Voice.dmg`,
   the README's download link, always serves the newest). `--verify-tag` keeps `gh` from
   making a tag of its own, on another commit, were the tag not pushed:

   ```sh
   gh release create vX.Y.Z target/release/School-of-Voice.dmg --verify-tag \
     --title "School of Voice X.Y.Z" --notes-file <release notes>.md
   ```

   The release notes are for someone who uses the app: short, what they will notice, with
   a link to the changelog for the rest.

**What every release keeps:** the asset named `School-of-Voice.dmg`; the same Developer ID
team and the bundle ID `dev.eugene.schoolofvoice` (macOS ties the microphone grant to both:
with another, every installed copy is asked again); the DMG signed with
`-i dev.eugene.schoolofvoice.dmg`; the app notarized with its ticket stapled.

The app never looks for a newer version by itself: it opens no network connection outside
the engines' downloads (AGENTS.md, "Fully local"). A new release reaches people through the
release page.

The tag, the release and `master` are public: each one only on the maintainer's word.

## Art

- `make icon` makes the app icon of its drawing (`app/macos/src/icon.rs`), twice:
  `packaging/AppIcon.icon`, an Icon Composer document that `actool` compiles into
  `packaging/Assets.car`, the layered icon macOS 26 and later light as glass; and
  `packaging/AppIcon.icns`, the bitmaps older systems read. It needs Xcode 26 or later.
  All three are committed, so a build and a release need neither Xcode nor a drawing step.
- `make dmg` builds a DMG of the locally signed app for checking its window:
  `target/release/School-of-Voice-local.dmg`. It is not for publishing, and so does not
  have a release's name.
