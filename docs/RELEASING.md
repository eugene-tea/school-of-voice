# Releasing School of Voice

The public build is a DMG, signed with a Developer ID and notarized by Apple, published on
GitHub Releases, with the info page on GitHub Pages. Every step that publishes something is
the maintainer's to run, or runs on the maintainer's word.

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

   It asks for the password, which so stays out of the shell's history. A profile stored for
   another app of the same team works as well.

3. **Environment** (on the `make` line, or in a shell profile):

   ```sh
   export DEVELOPER_ID="Developer ID Application: Your Name (TEAMID1234)"   # or its SHA-1
   export NOTARY_PROFILE=school-of-voice-notary
   ```

4. **The default branch**, once `master` exists (the first release makes it): Repository
   Settings → General → Default branch → `master`, so that the repository opens on the
   released files. Pull requests still go to `dev`: `.github/workflows/pr-to-dev.yml`, which
   GitHub runs from the default branch, moves one opened against `master`.

5. **GitHub Pages**, once `master` exists. Repository Settings → Pages → Build and
   deployment → Deploy from a branch → `master`, folder `/docs`. The page is
   `docs/index.html` (one static file with its pictures and its typeface beside it;
   `docs/.nojekyll` serves the folder as is). It appears at
   https://eugene-tea.github.io/school-of-voice/. The mark behind its title is written by
   `scripts/page-art.py` from the icon's measures. Between releases a change to it reaches
   `master` with `scripts/master-commit.sh repo`.

## Each release

1. Set the version in `Cargo.toml` (`version = "X.Y.Z"`); the bundle and the DMG take it
   from there. Run `make check` (it also updates the version in `Cargo.lock`).
2. In `CHANGELOG.md`, head what was under Unreleased with `## X.Y.Z — YYYY-MM-DD`. That
   section becomes the message of the release's commit on `master`.
3. Commit the bump on `dev`: `Cargo.toml`, `Cargo.lock` and the changelog together.
   `make release` builds only the last commit of `dev`, as committed: it refuses uncommitted
   or untracked files, another commit, a version that is tagged already or has no section in
   the changelog. It builds with `--locked`, which fails on a `Cargo.lock` that still names
   the old version.
4. Optional: `DRY_RUN=1 make release` builds everything except the signing and notary steps,
   which it prints; what a real release refuses, it only warns of. Its DMG holds an unsigned
   app and is named `School-of-Voice-DRY-RUN.dmg`: never publish it.
5. `make release` (or `make release DEVELOPER_ID=… NOTARY_PROFILE=…`):
   - builds and bundles a fresh app, and checks that the binary does not name the home
     folder of the Mac it was built on (an account's name);
   - signs it with the Developer ID: hardened runtime, secure timestamp,
     `packaging/entitlements.plist` (one entitlement, the microphone; the file says why);
   - notarizes the app on its own (a zip of it,
     `xcrun notarytool submit --keychain-profile … --wait`) and staples the ticket to the
     bundle (`xcrun stapler staple`, then `validate`), so Gatekeeper accepts it without
     reaching Apple;
   - builds `target/release/School-of-Voice.dmg` (`scripts/dmg.sh`, dmgbuild, no Finder
     scripting) around the stapled app and signs it;
   - submits the DMG the same way and staples its ticket too; on any rejection it prints the
     notary log and stops;
   - checks Gatekeeper: `spctl -a -t open --context context:primary-signature -vv` on the
     DMG and `spctl -a -t exec -vv` on the app;
   - copies the DMG to `School-of-Voice-X.Y.Z.dmg` for the archive, and names the commit it
     was built from.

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

   The release notes are for someone who uses the app: short, what they will notice, with a
   link to the changelog for the rest. Their first lines show in the app's update alert (up
   to six lines, Markdown reduced to plain text), so they lead with what people will notice.
   When `scoring/uv.lock` or `scoring/openpronounce/uv.lock` changed since the last release,
   those first lines also say that the update brings a newer engine and how large its
   download is (`school-of-voice engines` on engines of the last release prints both): the
   click on **Install and Relaunch** is the person's yes to it, and the new version starts
   that download by itself.

**What every release must keep, or installed copies cannot update themselves:** the asset
named `School-of-Voice.dmg` on the release; the same Developer ID team (the running app
reads its own team and designated requirement, and the new app must match both); the bundle
ID `dev.eugene.schoolofvoice` (macOS ties the microphone grant to it and the team as well:
with another, every installed copy is asked again); the DMG signed with
`-i dev.eugene.schoolofvoice.dmg`; the app notarized with its ticket stapled (`make release`
does both); a higher version, and a release version: a tag with a pre-release part
(`v0.1.0-rc.1`) is never offered or installed.

An installed copy asks GitHub for the newest release when its window is opened, at most once
a day and not at all once that is turned off in Settings, and installs one only on a click
(AGENTS.md, "Fully local"; `app/macos/src/updates.rs`). So a release reaches people from the
moment it is published.

The tag, the release, `master` and the Pages deploy are public: each one only on the
maintainer's word.

## A patch

A fix that cannot wait for the rest of what `dev` holds is released from a branch of its
own, cut from the commit of `dev` that the release it fixes was built from
(`master-commit.sh` named it, and so does that release's About panel):

1. The fix is made on `dev` first, like any change, with its line in the changelog.
2. `git worktree add <folder> -b patch-X.Y.Z <that commit>` (a folder of its own leaves
   `dev`'s checkout and its build as they are), and in it `git cherry-pick` the fix.
3. Steps 1 to 3 of a release on that branch: the version, the changelog section with the
   fix's line, `make check`, one commit.
4. `RELEASE_BRANCH=patch-X.Y.Z make release` there. Without the variable the release refuses
   a commit that is not `dev`'s last.
5. Steps 7 and 8, with `RELEASE_BRANCH=patch-X.Y.Z scripts/master-commit.sh release …`:
   `master`'s commit then has the patch branch's files. The branch is pushed beside `dev`.
6. On `dev` the changelog gets the same section under Unreleased, and the fix's line leaves
   Unreleased. The version on `dev` is set to its next release's, if it is not above the
   patch's already: a build of `dev` that calls itself an older version is offered the patch
   as an update.

## Art

- `make icon` makes the app icon of its drawing (`app/macos/src/icon.rs`), twice:
  `packaging/AppIcon.icon`, an Icon Composer document that `actool` compiles into
  `packaging/Assets.car`, the layered icon macOS 26 and later light as glass; and
  `packaging/AppIcon.icns`, the bitmaps older systems read. It needs Xcode 26 or later. All
  three are committed, so a build and a release need neither Xcode nor a drawing step.
- `make dmg` builds a DMG of the locally signed app for checking its window:
  `target/release/School-of-Voice-local.dmg`. It is not for publishing, and so does not have
  a release's name.
