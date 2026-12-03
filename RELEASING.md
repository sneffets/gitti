# Releasing

Releases are built by the GitHub Actions workflow
[`.github/workflows/release.yml`](.github/workflows/release.yml). It builds gitti and gitty
for Windows, macOS and Linux, packages one archive per app and platform, signs them where
the secrets are configured, attests their build provenance and writes `SHA256SUMS`. A version
tag drafts a GitHub release with all files; publishing it stays a manual step.

| File | Contents |
| --- | --- |
| `gitti-<v>-windows-x86_64.zip` | `gitti.exe`, licences, README.txt |
| `gitty-<v>-windows-x86_64.zip` | `gitty.exe`, licences, README.txt |
| `gitti-<v>-macos-universal.zip` | `gitti.app` (Apple silicon + Intel) with its licences |
| `gitty-<v>-macos-universal.zip` | `gitty` (Apple silicon + Intel), licences, README.txt |
| `gitti-<v>-linux-x86_64.tar.gz` | `bin/gitti`, desktop entry, icons, licences, `install.sh`, README.txt |
| `gitty-<v>-linux-x86_64.tar.gz` | `gitty`, licences, README.txt |
| `SHA256SUMS` | the SHA-256 of every archive |

Each app keeps its own version (`crates/gitti-app/Cargo.toml`, `crates/gitty/Cargo.toml`,
shown in About / `--version`); each archive carries its app's version. The release itself is
named after gitti's version.

## Cutting a release

1. Set the versions in `crates/gitti-app/Cargo.toml` and, if gitty changed,
   `crates/gitty/Cargo.toml`; build once so `Cargo.lock` follows, commit.
2. Tag the commit with `v` + gitti's version and push the tag:

   ```sh
   git tag -s v0.2.0 -m "gitti 0.2.0"
   git push origin v0.2.0
   ```

   The workflow refuses a tag that differs from gitti's version. A version with a suffix
   (`v0.3.0-rc.1`) becomes a pre-release.
3. Wait for the run (about an hour: fat-LTO builds start cold, see below). With SignPath
   configured, approve the signing request on SignPath while the `sign (Windows, SignPath)`
   job waits (up to an hour).
4. Open the draft on the releases page, check the notes (they say per platform whether it is
   signed / notarized; "Generate release notes" adds the changes) and the files, publish it.

Running the workflow again for the same tag replaces the files of the draft; a published
release is never changed.

**Test run:** Actions ▸ release ▸ Run workflow, on any branch. It builds and packages
everything and leaves the files as workflow artifacts (no release). Its options: the profile
(`release-lowmem` builds much faster), submitting to SignPath (each request needs an
approval there), attestations (public: they go into the Sigstore transparency log). A test
run that neither signs nor attests uses the Rust build cache; release builds never do, so
no other run's cache can end up in a signed file.

## Runners and build profiles

The `release` profile (fat LTO, one codegen unit) needs more than 6 GB in its last rustc.
GitHub's standard runners for public repositories:

| Job | Runner | CPUs / RAM | Profile |
| --- | --- | --- | --- |
| Windows build | `windows-2025` | 4 / 16 GB | `release` |
| macOS builds (arm64 cross-compiled, x86_64) | `macos-15-intel` | 4 / 14 GB | `release` |
| macOS packaging (lipo, sign, notarize) | `macos-15` (arm64) | 3 / 7 GB | (no build) |
| Linux build + packaging | `ubuntu-22.04` | 4 / 16 GB | `release` |
| SignPath, Windows packaging, checksums, release | `ubuntu-24.04` | | |

The arm64 macOS runners have 7 GB, too little for fat LTO, so both macOS architectures build
on the Intel runners. Should those go away, build arm64 on `macos-15` with `release-lowmem`
(no LTO, a somewhat larger binary). Linux builds on Ubuntu 22.04 so the binaries need only
glibc 2.35 (Debian 12, Ubuntu 22.04 and newer).

## Secrets and variables

Everything is optional: without it the workflow still builds and packages, and says in the
run and in the release notes what is not signed.

The jobs that sign (`sign (Windows, SignPath)`, `package (macOS universal)`) run in the
environment **`release`**; GitHub creates it on the first run. Put the secrets below into it
(Settings ▸ Environments ▸ release, or `gh secret set NAME --env release`), the variables into
it or into the repository's variables (`gh variable set NAME`). To keep the secrets away from
anything but releases, set its "Deployment branches and tags" to "Selected branches and
tags" with the tag rule `v*` and the branch `main`; test runs from other branches then stop
at those two jobs ("not allowed to deploy"), so start test runs from `main`.

### Windows: SignPath

| Name | Kind | Value |
| --- | --- | --- |
| `SIGNPATH_ORGANIZATION_ID` | variable | the organization ID (SignPath ▸ Settings); switches signing on |
| `SIGNPATH_PROJECT_SLUG` | variable | the project's slug, e.g. `gitti` |
| `SIGNPATH_SIGNING_POLICY_SLUG` | variable | `release-signing` (or `test-signing` while trying it out) |
| `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | variable | optional; empty = the project's default configuration |
| `SIGNPATH_API_TOKEN` | secret | API token of a SignPath CI user that may submit to that policy |

Getting there:

1. SignPath Foundation signs open source projects for free, but only projects that already
   have releases: publish the first release unsigned.
2. Publish the code signing policy: [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) (linked
   from the README and every release's notes). Turn on multi-factor authentication for
   GitHub (and later SignPath).
3. Apply at <https://signpath.org/apply> with the repository, the releases page, the policy
   page, the build system (GitHub Actions) and the licence (GPL-3.0-or-later).
4. After the approval, in SignPath: check that the project is linked to the trusted build
   system "GitHub.com"; set the project's artifact configuration to
   [`.github/signpath/artifact-configuration.xml`](.github/signpath/artifact-configuration.xml)
   (it signs `gitti.exe` and `gitty.exe` inside the artifact zip and checks product name and
   version); add a CI user, create its API token and make it a submitter of the signing
   policy; make yourself the policy's approver.
5. Set the variables and the secret above. Do a test run with "sign-windows" against the
   `test-signing` policy if you have one.

The Windows executables carry ProductName `gitti` and the release's version as ProductVersion
(`crates/gitti-app/win_resource.rs`); SignPath refuses files whose metadata differ.

### macOS: Developer ID and notarization

| Name | Kind | Value |
| --- | --- | --- |
| `MACOS_CERTIFICATE_P12` | secret | the "Developer ID Application" certificate with its private key, exported as .p12, base64-encoded; switches signing on |
| `MACOS_CERTIFICATE_PASSWORD` | secret | the export password of that .p12 |
| `APPLE_API_KEY` | secret | notarization: the App Store Connect API key (the `.p8` file's text) |
| `APPLE_API_KEY_ID` | secret | its key ID |
| `APPLE_API_ISSUER_ID` | secret | the issuer ID of the account's API keys |
| `APPLE_ID`, `APPLE_ID_PASSWORD`, `APPLE_TEAM_ID` | secrets | alternative to the API key: Apple ID, an app-specific password, team ID |

- **Certificate:** in Xcode (Settings ▸ Accounts ▸ Manage Certificates ▸ + ▸ Developer ID
  Application) or on developer.apple.com (Certificates ▸ +). Export it with its key from
  Keychain Access (right-click ▸ Export, format .p12, with a password), then
  `base64 -i developer-id.p12 | gh secret set MACOS_CERTIFICATE_P12 --env release`.
  Note that a Developer ID certificate names its holder: anyone can read the account
  holder's name (or company name) from the signature of the signed app.
- **API key** (preferred): App Store Connect ▸ Users and Access ▸ Integrations ▸ App Store
  Connect API ▸ Team Keys, generate a key with the role "Developer"; download the `.p8` (only
  possible once), note the key ID and the issuer ID shown above the list.
  `gh secret set APPLE_API_KEY --env release < AuthKey_<id>.p8`.
- **Apple ID instead:** an app-specific password from account.apple.com ▸ Sign-In and
  Security ▸ App-Specific Passwords; the team ID is under Membership details on
  developer.apple.com.

In the workflow the certificate goes into a temporary keychain with a random password
(`scripts/macos-keychain.sh`), which is deleted at the end of the job. gitti.app and gitty
are signed with the hardened runtime and a secure timestamp, submitted with
`xcrun notarytool`, and the app gets its ticket stapled (gitty, a bare binary, can't hold
one; Gatekeeper fetches it online).

No entitlements are needed under the hardened runtime: gitti is not sandboxed; starting
`git`, `ssh` and its own binary (as askpass helper) is not restricted, nor are unix sockets,
the network or Metal; it uses no JIT, writable-executable memory, `DYLD_*` variables,
foreign libraries or Apple Events.

**Without these secrets** (the current state) the app and gitty are signed ad hoc, like
`scripts/bundle-macos.sh` does, and are not notarized. macOS then refuses to open them the
first time. To open gitti anyway: try to open it once, then System Settings ▸ Privacy &
Security ▸ **Open Anyway** (and confirm); or remove the quarantine flag in a terminal:
`xattr -dr com.apple.quarantine /Applications/gitti.app` (gitty:
`xattr -d com.apple.quarantine gitty`). Or build it yourself with `scripts/bundle-macos.sh`.

### Linux

No signing: the attestation and `SHA256SUMS` are the proof of origin.

## Verifying a download

Every archive and `SHA256SUMS` have a build provenance attestation: a signed statement that
the file was built by this repository's release workflow, from which commit and tag. With the
[GitHub CLI](https://cli.github.com/):

```sh
gh attestation verify gitti-0.2.0-linux-x86_64.tar.gz --repo sneffets/gitti
```

Checksums (in the folder holding the downloads and `SHA256SUMS`):

```sh
sha256sum --check --ignore-missing SHA256SUMS        # Linux
shasum -a 256 --check --ignore-missing SHA256SUMS    # macOS
Get-FileHash gitti-0.2.0-windows-x86_64.zip          # Windows PowerShell: compare by eye
```

Signatures: Windows, the file's Properties ▸ Digital Signatures (or
`Get-AuthenticodeSignature gitti.exe`); macOS, `codesign -dv --verbose=2 gitti.app` and
`spctl --assess -vv gitti.app` (accepted only when notarized).

## Packaging locally

The workflow's packaging is `scripts/package-release.sh`; it takes built binaries:

```sh
cargo build --release -p gitti-app -p gitty
scripts/package-release.sh macos dist target/release      # this Mac's architecture
scripts/package-release.sh linux dist target/release
scripts/package-release.sh windows dist target/release    # from gitti.exe / gitty.exe
```

Two binary folders for macOS (`… macos dist arm64-dir x86_64-dir`) make universal binaries
with `lipo`. With `MACOS_SIGN_IDENTITY` (a Developer ID identity in the login keychain) and the
notarization variables of the table above it signs and notarizes like the workflow.
