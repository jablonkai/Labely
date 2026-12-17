# Releasing

A tag releases Labely (ADR-0039). The version is the `version` of `[workspace.package]` in
`Cargo.toml`; the desktop packages, the Android app and the release build of the iOS app take
it from there.

## Steps

1. Set the version in `Cargo.toml` and `MARKETING_VERSION` in the Xcode project (two places).
   `cargo xtask ci` fails when they differ.
2. Merge that to `main`.
3. Tag the commit and push the tag: `git tag v0.2.0 && git push origin v0.2.0`. A version with
   a suffix, such as `v0.2.0-rc.1`, becomes a pre-release. The tag must be the `Cargo.toml`
   version: the mobile builds read the file, not the tag. No release workflow has run yet, so
   make the first tag a pre-release.
4. The Release workflow builds everything and publishes the GitHub release:
   - the `labely` CLI archives for five targets with the shell and PowerShell installers,
   - the studio as dmg, MSI, AppImage and deb,
   - the Android APK, when the upload key is set,
   - `SHA256SUMS` over every file.
5. Download the `store-android` and `store-ios` artefacts of the run and upload the AAB to the
   Play Console and the IPA to App Store Connect (Transporter). Without the Android secrets
   the AAB is not signed, and without the Apple secrets there is no IPA.

The release is green without any secret: the packages are then unsigned, and the run says so
in a notice. Check the notices before you announce a release. The shell and PowerShell
installers download from the release, so they fail while the repository is private.

The Android version code is the version with two more digits: `1.2.3` is `100200399` and
`1.2.3-rc.4` is `100200304` (ADR-0040). The version must be `X.Y.Z` or `X.Y.Z-rc.N`: any
other suffix, such as `-beta.1`, fails the Android build, because it would share a version
code with a release candidate. `N` is at most 98: a higher candidate has no version code of
its own and fails the build too, unless `-Plabely.versionCode` sets the code.

Check a download with `sha256sum --check --ignore-missing SHA256SUMS`.

## Secrets

Every secret is optional. Without it the step is skipped and the package is not signed.

| Secret | Used for |
|---|---|
| `MACOS_CERTIFICATE` | Developer ID Application certificate, a base64 `.p12` |
| `MACOS_CERTIFICATE_PASSWORD` | the password of that `.p12` |
| `MACOS_SIGNING_IDENTITY` | the identity, `Developer ID Application: Name (TEAMID)` |
| `APPSTORE_API_KEY` | App Store Connect API key, the text of the `.p8`; notarises the studio and signs the iOS app |
| `APPSTORE_API_KEY_ID` | the key id |
| `APPSTORE_API_ISSUER_ID` | the issuer id |
| `APPLE_TEAM_ID` | the team of the iOS app |
| `ANDROID_KEYSTORE` | Play upload keystore, base64 |
| `ANDROID_KEYSTORE_PASSWORD` | the keystore password |
| `ANDROID_KEY_ALIAS` | the key alias |
| `ANDROID_KEY_PASSWORD` | the key password |

The App Store Connect key needs the Admin role, because Xcode creates the distribution
certificate and the profile with it.

A secret is set as `env:` on the one step that signs, never in `GITHUB_ENV`, and that step
removes the key file it wrote (`upload.jks`, `AuthKey.p8`) when it ends. So no other step and
no post step of an action sees a signing secret. Keep it that way when you change a workflow.

A pull request never gets a signing secret. `release-studio.yml` and `release-mobile.yml` have
no `pull_request` trigger. `check-studio.yml` and `check-mobile.yml` call them for a pull
request without `secrets:`, so the same jobs build unsigned packages. An `if:` or an empty
`env:` in the signing step is not enough, because the runner still receives every secret the
job names. Starting the two workflows by hand (`workflow_dispatch`) does use the secrets: do
that only on a branch whose code you have read.

## Third-party actions

Every action, also GitHub's own (`actions/*`), is pinned to a full commit SHA, with the
version in a comment: `uses: owner/action@<40-character SHA> # v1.2.3`. `ci.yml` and
`advisories.yml` run with a read-only token.

Dependabot (`.github/dependabot.yml`) opens one pull request a week with the action updates:
the new SHA and version comment of each pinned action. Before you merge it, check that:

- Each pin is still a 40-character SHA with its `# vX.Y.Z` comment, and it is the same in
  every workflow that uses the action.
- The SHA is the commit of that version tag in the repository of the action
  (`gh api repos/<owner>/<repo>/commits/<tag> --jq .sha`).
- The release notes of the action name no change that the workflows depend on, above all for
  a new major version.
- `.github/workflows/release.yml` is not in the diff. Dependabot is told to skip it, because
  the file is generated (see below).

CI on the pull request runs `ci.yml`, and `release-studio.yml` or `release-mobile.yml` when
that file changes. `release-checksums.yml` and the jobs of `release.yml` after the plan do not
run for a pull request, so read their part of the diff with more care.

To update an action by hand, take the SHA with the same `gh api` command and change the SHA
and the comment in every workflow. The actions of `release.yml` are pinned in
`dist-workspace.toml` (`[dist.github-action-commits]`), and only by hand.

## AppImage tools

`cargo xtask package` downloads AppRun, linuxdeploy, the linuxdeploy AppImage plugin and the
AppImage runtime from fixed releases and checks their SHA-256 (ADR-0038). Nothing updates these
pins by itself. To update one, change its tag and the digests of all four architectures in
`appimage_tools` in `xtask/src/main.rs`:

- Take a versioned release, never `continuous`.
- Compute each digest from your own download, and compare it with the one GitHub reports, if
  there is one: `gh api repos/<owner>/<repo>/releases/tags/<tag> --jq '.assets[]|.name,.digest'`.
- With a new cargo-packager version, check in its `src/package/appimage/` that the file names
  are still the same. It downloads a file itself when it does not find it under its name.

## Changing the release workflow

`.github/workflows/release.yml` is generated. Change `dist-workspace.toml`, take out its
`allow-dirty` line (dist refuses to write the file while it is there), run
`dist generate --mode ci` and put the line back. Then repeat the fixes that dist 0.34.0 has no
setting for. `git diff` shows them, and `cargo test -p xtask` checks them:

- Change the three `uses: $/.github/workflows/` lines to `uses: ./.github/workflows/`.
- Set the permissions of the workflow to `"contents": "read"`, and give the `host` job
  `"contents": "write"`. The checksum job gets its own from `dist-workspace.toml`.
- Pass the tag to a shell as `TAG` in the `env:` of the step, never as `${{ ... }}` in `run:`.
  There are five places: `plan`, the two `dist build` steps, `dist host` and
  `gh release create`. The `Build artifacts` step needs `shell: bash` for that.

## Local release builds

```sh
cargo xtask package                                    # studio packages
dist build --artifacts=local --target <triple>         # CLI archive
(cd mobile/android && ./gradlew :app:bundleRelease :app:assembleRelease)   # AAB and APK
(cd mobile/ios/Labely && xcodebuild archive -quiet -project Labely.xcodeproj -scheme Labely \
  -destination 'generic/platform=iOS' -archivePath /tmp/Labely.xcarchive CODE_SIGNING_ALLOWED=NO)
```

The Android build signs when `LABELY_KEYSTORE_FILE`, `LABELY_KEYSTORE_PASSWORD`,
`LABELY_KEY_ALIAS` and `LABELY_KEY_PASSWORD` are set.
