# Releasing MailCraft

## Fork Windows native-content input

The owner restricted this fork to Windows on2026-11-10 until further notice.
Application CI targets Windows and retains native Clippy, tests and the i686
dependency regression. Wasm and other desktop application jobs are paused.
The normal release includes the Windows x64 portable/MSI outputs only,
the x64 content-runtime input, signed checksums and build provenance. The other
platform recipes and historical table below remain preserved; they do not
describe this fork's current delivery scope. Source/security/checksum utility
jobs can still use Linux runners without building a Linux application.
Non-Windows jobs require `MAILCRAFT_NON_WINDOWS_ENABLED` to be exactly `true`;
the repository variable is unset, which keeps them paused. Leave it unset unless
the owner explicitly extends platform scope and the corresponding CI/release
handoffs and acceptance inventory are updated. Windows delivery does not set it.

This fork checks releases at `Darkaxt/mailcraft` and carries its own release
checksum public keys. Preserve the owner's update opt-in; changing the source
does not enable updates. Private signing keys belong in protected local settings
and the existing protected release environment, never this repository.

Windows x64 portable and MSI packages include all seven Craft content workers,
the local Tesseract runtime, English/Spanish/Greek models, provenance and licences.
`native/craft-content/release-runtime.json` pins the independently qualified
manifest and its exact source inputs. Requalify and update that selection if an
adapter, shared protocol or selected source changes. Do not substitute the latest
installed Craft engines for these source-bound workers.

`sourceFiles` pins canonical LF checkout bytes. `qualifiedSourceFiles` retains
the original qualified byte hashes, and `qualifiedLineEndings` records whether
those exact bytes were LF or CRLF. Packaging requires both hashes: it reconstructs
the original qualified bytes from the canonical file and refuses any other
change. The exact source files have LF attributes so Windows and Unix validate
the same source, without weakening a hash or rebuilding unchanged worker payloads.

Before pushing the final version tag, prepare a ZIP of the qualified runtime's
contents (with `runtime.json` at the ZIP root) and attach it to that version's
draft release as `mailcraft-<version>-windows-x64-content-runtime.zip`. This is an
unpublished release input, not an intermediate product publication. Record its
exact repository, version tag, numeric asset ID, file name, byte count and SHA-256
in `release-runtime.json`'s `releaseInput` before the final source commit. A draft
may be prepared against `main`; bind its final target commit and assembled release
notes after CI passes and before tagging. Download the input by its numeric asset
API; draft-by-tag discovery is not a reliable input address. GitHub rejected the
read-only compiler token at this draft endpoint in release run42831898498. A
separate non-compiling input job uses the protected release writer role to read
and verify the exact archive and every manifest member. Its sealed artifact and
independent output digest go straight to the signing/package job, which checks
that digest itself; the runtime never passes through a compiler job, whose build
scripts could otherwise alter it before a later seal. Compiler jobs retain
read-only repository access, never read the draft API or receive the writer token,
and hand on only the two programs with their own SHA-256 job digest. The signing/package job copies
the same runtime into the portable tree and generated MSI component fragment,
and retains the input ZIP in the final checksum-bound release asset set. It
does not execute a worker, OCR or a program built by the preceding job. The
existing release checks and explicit final publication still apply. Dry runs
also need this prepared input for their selected version and must be dispatched
on an approved version tag, preserving the existing tag-only release environment.

The draft refresh uses the committed numeric release ID and preserves the exact
runtime asset ID, name, size and digest. It verifies the matching local ZIP and
checksum entry before replacing generated outputs, and independently reads back
the complete asset set. It never reuploads that pinned input or treats a failed
draft-by-tag lookup as permission to create another release. Published releases,
changed source/notes and unexpected owner assets are preserved. An uncertain
upload stops the workflow for inspection; it is not automatically retried.

### Pointing the fork's draft at another commit

`packaging/ci/refresh-draft.py` compares the prepared draft with the tagged commit exactly and
stops the run at "Make the draft release" when they differ. After every new commit (the runtime
binding, a CI fix), and before the tag is pushed, send **one** PATCH of the draft with all three:

- `tag_name`: `v<version>`. An edit without it can leave the draft named `untagged-…`.
- `target_commitish`: the full SHA of the commit the tag points at, never `main`.
- `body`: that commit's `packaging/release-notes.md`, with `GITHUB_REPOSITORY` replaced by
  `Darkaxt/mailcraft`.

Read the draft back and check the tag name. If the run already failed on this, correct the draft
the same way and rerun the failed jobs; the tag stays where it is.

### What an upstream merge must keep for the fork's release

Upstream starts a release by hand on `main`. The fork starts it by pushing the version tag, so
these stay, each marked "(The fork: …)":

- `.github/workflows/release.yml` runs on a pushed `v*` tag.
- `packaging/ci/release-gate.sh` also accepts a pushed `refs/tags/v*`, from `darkaxt` alone.
- `xtask/src/workflows.rs` leaves `release.yml` out of `gates()` and `retention()`.

Without them the gate refuses the tag and nothing is released. New upstream code may also use
`ews_extra` and `ews_extra_syncing()`: the fork's names are `extra_runs` and
`extra_runs_syncing()`.

For local packaging, pass the exact qualified folder with
`packaging/windows/package.ps1 -Arch x64 -ContentRuntime <folder>` (or set
`MAILCRAFT_CONTENT_RUNTIME` for that child only). Build-only compilation does not
package it; an x64 package without it fails. Other architectures never receive
the x64 payload. `-PackageRoot` selects a new exact scratch directory; on the
maintained Windows host its default is a unique `D:/Temp/mailcraft-package-*`
directory for native/package I/O. Existing scratch and deliverables are preserved.
The receipt records the path and input. After consumers/verification finish,
retire disposable package/download trees with the installed transactional-cleanup
helper; no packaging script recursively deletes a previous tree. Preserve the
versioned final MSI/portable/runtime ZIPs and required release receipts.

> **Last reviewed:** 2026-10-18 · **Last updated:** 2026-12-14 · **Change:** patch · **Status:** releases v0.1.0 to v0.18.0 were built and published by `release.yml` and `package.yml` on GitHub's runners, for every platform in the table below; v0.5.0 is the first with MailCraft's own release signature (`SHA256SUMS.txt.sig`, verified by the in-use key), and the Windows files are signed by UCS Care Group Limited since v0.17.0; the macOS ones aren't signed with an Apple certificate yet (gap #18).

This file is MailCraft's release recipe. The scripts in `packaging/` are WordCraft's with MailCraft's
names, and differ from them only where the program does (what it opens, its description, its
permissions, its own installer identity), so a release has exactly the files a Craft app's has,
under the same names.

MailCraft lives outside the storytold organisation, so it cannot use the organisation's shared
release workflow (that one needs the organisation's runners and its `release` environment).
`.github/workflows/release.yml` and `package.yml` are MailCraft's own and run on GitHub's
standard runners in any public repository, a fork included. If the repository moves into the
organisation, call `storytold/craft-common-actions/.github/workflows/release.yml` instead, as
WordCraft does.

1. Release notes: `packaging/release-notes.md` is the release's text on GitHub and on the
   website's changelog, which shows it as written. It opens with **MailCraft <version> in short**:
   a headline list of six to ten lines, a few words each, of what a tester would notice (the main
   new features, then safety and sturdiness in a line each, then a line pointing to the fixes), each with
   its issue linked where there is one. **What's new** then says what each feature does. Under
   **Fixes**, one line for each user-visible fix, each linking the issue it resolves (or its PR
   when there was no issue) in full, `[#123](https://github.com/GITHUB_REPOSITORY/issues/123)`,
   because the website does not link a bare `#123`; thank whoever reported it. Check the list
   against everything merged since the
   last tag, `gh pr list --state merged --search "merged:>YYYY-MM-DD" --json number,title,closingIssuesReferences`:
   every user-visible change is in the notes, and a security fix always is. Lines are added as
   fixes merge and cleared when the next release's notes start.

   A pull request doesn't edit **Fixes** or **What's new** in `packaging/release-notes.md`: it
   adds its line as a file of its own, `packaging/release-notes.d/fixes/<issue>.md` (a feature:
   `new/<issue>.md`), named by the issue it resolves, or its own number, or a short name when it
   has neither, and holding the line exactly as it reads under the heading (`- …`, more than one
   if it needs). So two pull requests never conflict over the notes. `cargo xtask release-notes`
   prints the notes with every fragment joined in, newest first, and changes nothing; `cargo xtask
   ci` checks that they join. Before tagging, `cargo xtask release-notes --write` puts the
   fragments' lines at the top of their sections and removes the fragments, in the release's own
   pull request: what is tagged is what is released, and `release.yml` reads the file as before.
   **In short** and the closing paragraphs are written in the file itself.

   The documents' tables are joined the same way: a pull request adds its row of a document's
   **Revision history** (or of `ROADMAP.md`'s **Progress log**) as a file of its own,
   `docs/log.d/<document without .md>/revisions/<name>.md` (`progress/` for the progress log;
   [`docs/log.d/README.md`](log.d/README.md)). `cargo xtask docs-log` prints the documents with
   the rows joined in and changes nothing; `cargo xtask ci` checks them. In the same release
   pull request, `cargo xtask docs-log --write` puts the rows into their tables by date,
   newest first, and removes the fragments. Then set the status line of each document that got
   rows: **Last updated** is its newest row's date, and **Change** is the largest kind among
   them. Pull requests don't touch status lines, so this is the only place they change.
2. Bump the version: `cargo xtask version set 0.2.0` (the fork: `set 0.20.0.1`, upstream's version
   and a number of our own, 1 to 65535, that starts again at 1 with each upstream version;
   `Cargo.toml` then holds `0.20.0+1`, as Cargo takes three numbers, and the program, the tag and
   the file names all say `0.20.0.1`, which is a normal release) (the one source of truth is
   `[workspace.package] version`; the app shows it in `--version` and About, with the commit from
   `MAILCRAFT_BUILD_SHA`), commit, and get `cargo xtask ci` green.
3. Tag that commit `v0.2.0` and push the tag. The workflow refuses a tag that isn't the version in
   `Cargo.toml`, then builds:

| Platform | Artifacts | Signing |
|---|---|---|
| macOS | universal `MailCraft.app` in a `.dmg`, universal CLI zip | Developer ID + notarization (`APPLE_*` secrets) |
| Windows | x64, x86 and arm64 `.msi` + portable `.zip` | Azure Artifact Signing (`AZURE_*` secrets, OIDC sign-in) or a certificate (`WINDOWS_CERTIFICATE*`) |
| Linux | x86_64 and aarch64 `.AppImage` (+ `.zsync` for AppImageUpdate), `.flatpak` bundle, `.deb`, `.rpm`, `.tar.gz` | checksums |
| FreeBSD | x86_64 `.tar.gz` (built in a FreeBSD VM; tried on every release run, on a test build only when asked for; when the VM build fails, the release goes out without it and the run shows a warning) | checksums |
| Web | `mailcraft-web-<version>.tar.gz` (static site: `index.html`, wasm, glue, `manifest.json`) | checksums; the manifest's SHA-256 is in the release notes |

4. The run makes ONE **draft** GitHub release, `MailCraft v<version>` on that tag, with every file
   and a `SHA256SUMS.txt` (`sha256sum` format; `packaging/release-notes.md` is its text). Running
   the same tag again replaces the files of that draft; a release that is already published is
   never changed by the workflow (the run fails instead). A version with a suffix
   (`0.2.0-rc.1`) is marked as a pre-release.
5. A maintainer checks the draft (files, names, checksums, notes) and publishes it by hand:
   Releases › the draft › Edit › Publish release, or `gh release edit v0.2.0 --draft=false`.
   Nothing is public until then.
6. Announce it to the testers: a comment on [#11](https://github.com/UCSLabs/mailcraft/issues/11)
   headed `## MailCraft v<version> is out`, with the download link and the release's headlines
   (the tester welcome promises it): the notes' **in short** list. Add anyone who signed up since to #11's Testers table.

A pushed tag builds and signs only if its commit is on `main` and `ci-ok` passed on it: the first
job of `release.yml` (`version`) checks both and every other job needs it, so a tag on a branch
commit, or on a commit that CI never passed, stops before any signing secret is in reach. The
merge commit of a pull request that was up to date with `main` (as the release's own pull request
is) can be tagged as soon as it is merged: it holds the very tree the pull request's `ci-ok`
passed on, and that check stands for it, so the release doesn't wait for CI to run again on
`main`. That holds for the release's pull request, which always runs the whole suite (it changes
the workspace's `Cargo.toml`); a pull request that ran only the tests of the packages it changed
(CONTRIBUTING.md › Continuous integration) is better tagged once CI on `main` has passed. Any other commit is tagged once CI on `main` is green (a documentation-only commit runs
no `ci-ok` and can't be tagged). Building and signing are separate jobs. The Windows and macOS
programs are compiled in jobs that hold no signing secret and name no environment
(`package.ps1 -BuildOnly`, `package.sh --build-only`); each hands its binaries on as an artifact
with a list of their SHA-256 and gives that list's digest as a job output
(`packaging/ci/handoff.sh`). The jobs that sign check out the scripts afresh, check what they
downloaded against that digest, and sign and package it (`-SkipBuild -NoRun`,
`--skip-build --no-run`) with the systems' own signing tools and the pinned Artifact Signing
client; they never run cargo, rustup or a program built here. The programs are run (the CLI,
the window's `--version`, the MSI installed and removed) in check jobs that hold no secret. Every
release file comes with the digest of the job that made it, and the job that makes the draft
checks them all before it makes `SHA256SUMS.txt`, which it signs with the runner's OpenSSL, not
with anything compiled from this repository. `cargo xtask workflows` (part of `cargo xtask ci`)
fails when a job with a signing secret, an Azure sign-in, a keychain import or the `release`
environment runs cargo, rustup or a built program. Its one exception is the Google Play
uploader (below): built in a job without secrets and handed on by digest, it may run in a job
whose only secret is the Play key, and nothing else built may run there. Release builds use no build cache
(`Swatinem/rust-cache` is for CI only). The Google desktop client (`MAILCRAFT_GOOGLE_CLIENT_ID`,
`MAILCRAFT_GOOGLE_CLIENT_SECRET`) is read by the build jobs, which name no environment, so it is
a secret of the repository, not of the `release` environment.

Signing secrets (`APPLE_*`, `WINDOWS_CERTIFICATE*` and `AZURE_*`) are secrets of the `release`
environment, not of the repository. Windows signing with Azure Artifact Signing has no client
secret: the job signs in with GitHub's OIDC token (`azure/login`), which the app registration's
federated credential accepts only from the `release` environment; its secrets are
`AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_SIGNING_ENDPOINT`, `AZURE_SIGNING_ACCOUNT` and
`AZURE_CERT_PROFILE`. That environment accepts version tags (`v*`) only and waits
for a maintainer's approval; the Windows and macOS jobs that sign, and the job that makes the
draft, run in it, and only for a pushed version tag. Without the secrets the builds are unsigned
(ad-hoc on macOS) and the scripts say so, so forks still build. None is set yet, so every
release so far is unsigned. There is no riscv64 Linux build, and no Flathub manifest is published.

## Google Desktop OAuth release readiness

Desktop Google sign-in (#232) uses IMAP/SMTP XOAUTH2; it does not ship browser Gmail (#233).
The [account guide](google-accounts.md) is the user-facing reference. Before advertising Google
sign-in for general use, the maintainer should (done for MailCraft's registration in December
2026: verified by Google after a CASA assessment at AL1; repeat the checks for each
re-verification and the yearly CASA revalidation):

1. Supply and own the official **Desktop app** registration and its matching ID/registration
   value through the approved build configuration. Development accounts and personal test-client
   values must not become release defaults. Verify the produced binary and its ID/secret pair;
   the public client-ID option alone cannot configure a release. The registration secret comes
   only from the build or process environment, never a File → Options preference. Blank, invalid
   or mismatched registration must explain why Google sign-in is unavailable and retain
   app-password setup.
2. Confirm the requested scopes (`https://mail.google.com/ openid email`), audience, support and
   privacy information. MailCraft holds itself to every applicable CASA requirement
   ([`casa-requirements.md`](casa-requirements.md), which says which are open) whether or not
   Google asks for an assessment: it is the project's own minimum and the evidence for one. Complete the applicable [restricted-scope verification][google-verification]
   before unrestricted public rollout; review Google's assessment requirements for the actual
   data flow rather than assuming either that a server assessment is always required or that a
   native client is exempt from all verification. Changing publishing status alone is not proof
   of approval. Development/testing exceptions and test-user warnings are not public verification.
3. Exercise OAuth-first setup, explicit app-password fallback, unchanged existing accounts,
   canceled and successful same-primary-address conversion, rejection of Workspace aliases as
   account identities, restart/reconnect and token renewal against the release configuration.
   Verify that changing a public client ID cannot reuse another registration's secret. Keep
   ordinary automated CI on synthetic accounts and stand-ins.
   Manual real-account acceptance requires the account owner's approval and isolated saved data.
   An SMTP AUTH/QUIT check proves authentication, not delivery; sending needs a separately
   approved test recipient and message.
4. Retest the final patch with an unskipped `cargo xtask ci` and the relevant platform packages.
   Focused tests or a prior build's successful gates do not substitute for the final source tree.
   Windows manual acceptance does not certify every platform, Workspace policy or public client.
5. Keep review, merge and public release distinct. A development implementation can be reviewed
   before Google verification is finished; maintainer approval, the contributor's own CLA,
   project-owned registration and the applicable release requirements are still required.

As of the November 3 desktop acceptance, developer registrations demonstrated Gmail and
Workspace sign-in, legacy password restart/conversion, refresh and incoming synchronization;
SMTP authentication was checked on TLS 465 and STARTTLS 587 without sending. The project's
production registration and public verification are not claimed complete. The broader
interoperability limits remain in [gaps](gaps.md) and [Google acceptance scope](google-accounts.md#what-has-been-verified-and-what-has-not).

[google-verification]: https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification

## The release signature (`SHA256SUMS.txt.sig`)

Besides the operating systems' signatures, every release is signed by MailCraft itself: the job
that makes the draft signs `SHA256SUMS.txt` with an ed25519 key and puts the signature beside it
as `SHA256SUMS.txt.sig` (64 bytes in base64, one line). A copy of MailCraft that updates itself
takes a downloaded file only when that signature verifies by one of the two public keys it carries
(`RELEASE_KEYS` in `crates/net/src/update.rs`: the key in use and a spare), the file's SHA-256 is
the one the signed list gives for its name, and its version is newer than the running one. Until
the program carries real keys, it downloads nothing.

Such a file is installed when the owner presses Restart to update or quits: on Windows by Windows
Installer (`msiexec /i <file> /passive /norestart`, from a copy of the program in the data folder
once MailCraft has gone), on macOS by attaching the disk image read-only and swapping the app (it
must pass `codesign --verify` when the running app is signed), and for an AppImage by renaming the
new file over the old. Windows Installer and `hdiutil` are given a copy of the file in a folder
made for it alone, checked against the signed list's SHA-256 as it is opened, never the download
itself. So a release's packages must keep their names
(`mailcraft-<version>-<os>-<arch>.<ext>`), the `.dmg` must hold the app at its top, and the `.msi`
must keep its `UpgradeCode` and `AllowDowngrades` (going back installs the older `.msi` over the
newer), and it must install over an existing install into that install's folder (read from the
per-machine `App Paths` value, which only an administrator can change; an `INSTALLFOLDER` on the
command line wins), so that an update never moves a copy installed in a custom folder. An organisation installs the `.msi` with `DISABLEAUTOMATICUPDATES=1` to turn updating by
itself off for every user of the computer.

**On macOS a copy doesn't install updates by itself for now** (#497): it says a new version is
out, with a link to its page, as a copy installed by a package manager does. The builds are signed
ad hoc and not notarized (the project has no Apple Team ID yet), and an app swapped in place by
the program, in a folder it may not fully control, is what macOS's checks then judge; one update
that went wrong (0.8.1) left an app that wouldn't start. The code that installs from the disk
image is still built and tested, and comes back on with one switch, `MAC_SELF_INSTALL` in
`apps/mailcraft/src/install.rs`, once releases are signed with a Developer ID and notarized and
`mac_swap` requires the project's Team ID of the new app. On every system, a copy whose folder
(the one holding the app or the AppImage) it can't write to is told of new versions and installs
nothing; the `.msi`, installed by Windows Installer, isn't affected.

- **Making the keys (once):** `cargo xtask release-key new <folder>` writes two private keys,
  `mailcraft-release-key-in-use.pkcs8.b64` and `mailcraft-release-key-spare.pkcs8.b64` (base64
  PKCS#8, readable by their owner only), and prints the two public keys. It never writes over
  keys that are there. Keep both private keys offline, in two places; the spare is never used
  until the key in use is lost or stolen.
- **The secret:** the key in use goes into the `release` environment as `MAILCRAFT_RELEASE_KEY`
  (Settings › Environments › release › Environment secrets, or
  `gh secret set MAILCRAFT_RELEASE_KEY --env release < mailcraft-release-key-in-use.pkcs8.b64`),
  and nowhere else. The public keys go into `RELEASE_KEYS`; they are not secret.
- **Signing:** `packaging/sign-sums.sh <folder>` signs `<folder>/SHA256SUMS.txt` with the key
  from the environment, using OpenSSL 3 (`openssl pkeyutl -sign -rawin`, the same signature
  `cargo xtask release-key sign` makes). In the workflow it is the runner's OpenSSL, checked
  against its package's file list (`dpkg --verify`) before the key is handed to it; nothing is
  compiled or downloaded in that job, and no program built from this repository runs with the
  key. Locally, without OpenSSL 3, the script falls back to `cargo xtask release-key sign`.
  The dry run makes a throwaway key with `cargo xtask release-key new` and checks that the
  script's signature is byte for byte the one `cargo xtask release-key sign` makes with it (that
  job holds no secret, so it may build). The key is never printed or written to a file; the step names the public key
  it signed with. Without the secret (a fork, a dry run) it says "unsigned" and the run goes on:
  such a release has no `.sig`, and no copy of MailCraft installs it by itself.
- **Checking by hand:** the signature is a plain ed25519 signature over the bytes of
  `SHA256SUMS.txt`; any ed25519 tool verifies it with the public key from `RELEASE_KEYS`.
- **A lost or stolen key:** there is no way to take a key back from copies already out. Every
  copy shipped trusts both keys in its `RELEASE_KEYS` for good, and asks nobody whether one of
  them has been withdrawn, so whoever holds a leaked key can sign a release those copies will
  install, for as long as they run. When the key in use leaks (or may have):
  1. Take `MAILCRAFT_RELEASE_KEY` out of the `release` environment at once, and put the spare in
     its place; the leaked key never signs again.
  2. Make a new spare (`cargo xtask release-key new <another folder>`; keep its private half
     offline as before), and set `RELEASE_KEYS` to the old spare and the new one, dropping the
     leaked key.
  3. Ship that as a release straight away, signed with the old spare, said loudly in its notes:
     which key leaked (its public key) and from when.
  4. Tell owners, on the release page, the website and wherever else they listen, to update by
     hand from the release page rather than wait for the copy to do it, and to check what they
     download: its SHA-256 against `SHA256SUMS.txt`, the signature against the new public keys,
     and the build provenance (`gh attestation verify`, below). A copy that has installed this
     release no longer trusts the leaked key.

  Copies that never install that release, by hand or by themselves, go on trusting the leaked
  key; nothing can be done about them from here. When the spare leaks, the same steps, keeping
  the key in use and replacing the spare. When both leak, the release that drops them can't be
  signed by a key the copies out there trust: owners can only be told to install it by hand.

Every file of a release also gets a build provenance attestation (`actions/attest-build-provenance`):
a signed statement, kept by GitHub outside the release, of the workflow run and commit that made
it. Check a download with `gh attestation verify <file> -R UCSLabs/mailcraft`.

What the build fetches is pinned: every action by full commit SHA (Dependabot moves them, a week
after their release), the shared workflows of `storytold/craft-common-actions` by full commit SHA
(moved by hand), and every tool downloaded by URL by exact version and
sha256, checked before it is used: nfpm (`package.yml`), appimagetool and the AppImage runtime
(`packaging/linux/package.sh`), the Artifact Signing client (`packaging/windows/sign.ps1`),
rustup-init on FreeBSD and wasm-opt (`package.yml`). WiX 5.0.2 and its two extensions are NuGet
packages: `package.yml` downloads each by exact version and checks its sha256 before installing
the tool from the checked file (the extensions are fetched by `wix extension add`, after their
packages' hashes have been checked). trunk and wasm-bindgen come pinned through
`taiki-e/install-action`, and trunk runs offline so it downloads nothing itself; the
wasm-bindgen version in `package.yml` follows the one in `Cargo.lock`. To move a tool, change
its version and its sha256 together, taken from the file itself, in `package.yml` and
`reproducible.yml` (the browser build's tools) both.

Dry run: `gh workflow run release.yml --ref <branch>` builds everything on any branch, unsigned,
and keeps the files as workflow artifacts (FreeBSD only when asked for: it is slow), and their
`SHA256SUMS.txt` as `dry-run-sums` (the signing step says "unsigned"). It goes through the same
jobs as a tag's run (build, then package, then check), checks every file against the digest of
the job that made it, and checks that OpenSSL and xtask sign alike with a throwaway key. A dry run names
no environment, is given no secrets and publishes nothing.


Each release also carries `mailcraft-<version>.intoto.jsonl`: the build provenance GitHub attests
(which workflow run, at which commit, made each file), as a file, so it can be checked without
GitHub's command line (`gh attestation verify <file> -R UCSLabs/mailcraft` does the same
online).
## The GPG key

Linux package managers check GPG signatures, not the ed25519 one above. `packaging/sign-gpg.sh`
signs each .deb inside itself (`_gpgorigin`, as `debsigs` does) and `SHA256SUMS.txt` beside itself
(`SHA256SUMS.txt.asc`), and checks every signature with the public key alone before it is published.
Until there is a key it says so and the release goes on without. The dry run rehearses it on copies of
its own files with a throwaway key (`packaging/ci/rehearse-gpg.sh <folder>`, which runs on any computer
with `gpg` and `ar`): each signature must verify, and one by another key must not.

- **Making the key (once, by the owner, offline):** an ed25519 signing key of the project's own, with
  no passphrase and an expiry date: `gpg --quick-generate-key "MailCraft releases" ed25519 sign 2y`.
- **Why ed25519, which a quantum computer would break:** what checks these signatures can check nothing
  stronger yet. RFC 9980 gives OpenPGP post-quantum signatures (ML-DSA, SLH-DSA), but GnuPG, up to
  2.5.25 (December 2026), neither makes nor checks them, and `gpg` is what people check
  `SHA256SUMS.txt.asc` with and what `debsig-verify` runs by default. A signature is of no use to
  somebody who records it today: the risk is a forged one later, which the key's two years bound.
  Look again each time the key is renewed, and when a stable GnuPG checks RFC 9980 signatures: then
  the new key is one of those (ML-DSA-87 with Ed448, or SLH-DSA-SHAKE-256s, as mailbox keys have).
- **The public key** goes into the repository as `packaging/release-gpg.asc`
  (`gpg --armor --export <fingerprint>`), and its fingerprint on the website.
- **The secret** goes into the `release` environment as `MAILCRAFT_GPG_KEY`
  (`gpg --armor --export-secret-keys <fingerprint>`), and nowhere else. The script holds it in a folder
  of its own, removed when it ends.
- **Checking by hand:** `gpg --import packaging/release-gpg.asc`, then
  `gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt`.

## The Android release

**Off for now (since 0.14.0):** `release.yml`'s `android` and `android-e2e` jobs run only when the
repository variable `ANDROID_RELEASE` is `true`, and it isn't set, so a release has no APK and
nothing goes to Google Play. Android CI on pull requests is unchanged. What
follows is how it works when the jobs are turned back on.

The same version tag builds the Android app (`.github/workflows/android.yml`, called from
`release.yml` beside `package.yml`). It has the desktop's shape:

1. **Build, no secrets.** cargo-ndk builds the Rust library, Gradle makes the unsigned release APK
   and AAB (`versionName` is the tag's version; `versionCode` comes from `cargo xtask version-code`.
   The fork's is 1000000 plus the number of commits up to the tagged one, so it rises with every
   commit on `main`, whatever the version; a shallow checkout stops the build), and the files are
   handed on by digest.
2. **Sign, in the `release` environment, for a pushed version tag only.** The job checks the
   digest, decodes the upload keystore into the runner's temp folder, signs the APK (`zipalign`
   with 16 KB alignment, `apksigner`) and the AAB (`jarsigner`) with the Android SDK's own tools,
   verifies both and deletes the keystore (also when a step fails). Passwords are read from the
   environment by the tools and are never on a command line or in a log. No Gradle, cargo or built
   program runs in this job, so the signing configuration is not in the Gradle build at all
   (`cargo xtask workflows` checks the shape).
3. **Release.** The signed APK is `mailcraft-<version>-android.apk` in the GitHub release, in
   `SHA256SUMS.txt` and the provenance like every other file. `release.yml`'s `publish` takes it
   only when the Android run succeeded: an Android failure never blocks the desktop release.
4. **Google Play.** The signed AAB goes to the **internal** testing track as a draft with our own
   uploader, `cargo xtask play-upload` (`xtask/src/play_upload.rs`); no third party's action
   holds the Play key. A job without secrets builds it and hands it on by digest; the `play` job,
   in the `release` environment with `PLAY_SERVICE_ACCOUNT_JSON` as its only secret, checks the
   digests of the uploader and of the signed AAB and runs it. It makes Google's five requests
   (Android Publisher API v3) with the runner's `curl`, HTTPS only: an access token for the
   service account (a JWT signed RS256 with its key, scope `androidpublisher`, from
   `oauth2.googleapis.com/token`), `edits.insert`, `edits.bundles.upload`, `edits.tracks.update`
   (`internal`, status `draft`, the version code Play read from the bundle) and `edits.commit`.
   The service account's JSON is read from the environment only, and it, its key and the access
   token are never on a command line, in a file or in a log: curl reads each request from its
   standard input, and an error names the step and the HTTP status alone. The release is promoted
   by hand in Play Console. A failed upload is a warning, not a failed release: the `play` job may
   fail without failing the Android run. The Gradle Play Publisher plugin isn't used: it would add
   a build dependency (and a hash entry in `gradle/verification-metadata.xml`) to the app's own
   tree for something only the release job does.

**Secrets the owner adds** (in the `release` environment, none anywhere else):

| Secret | What |
|---|---|
| `ANDROID_UPLOAD_KEYSTORE_BASE64` | the upload keystore, `base64 -w0 upload.keystore` |
| `ANDROID_UPLOAD_KEYSTORE_PASSWORD` | its password |
| `ANDROID_UPLOAD_KEY_ALIAS` | the key's alias |
| `ANDROID_UPLOAD_KEY_PASSWORD` | the key's password (optional: the store's is used when it is absent) |
| `PLAY_SERVICE_ACCOUNT_JSON` | the Play service account's JSON (needs release rights on the app) |

The upload key is not the app signing key: Play keeps the app signing key and re-signs what is
uploaded. Without the first three secrets the Android files stay **unsigned**, a notice says so,
and they are kept as the workflow artifact `android-unsigned` (nothing goes to the release or to
Play). Without `PLAY_SERVICE_ACCOUNT_JSON` the signed AAB is kept as `android-signed-aab` and
not uploaded. A run by hand (workflow_dispatch) builds unsigned and holds no secret.

**Release-note lines for a phone app** are fragments named with a platform marker:
`packaging/release-notes.d/new/<issue>.android.md` (or `.ios.md`, `fixes/` too). Joining puts
`**Android:**` (or `**iOS:**`) after each line's dash; a fragment without a marker is the
desktop's (or everyone's) and is joined as written. An unknown marker fails `cargo xtask ci`.

## ArtCraft Launcher

The launcher installs a Craft app from its GitHub releases, finding the right file by name
(`<app>-<version>-<os>-<arch>.<ext>`) and checking it against `SHA256SUMS.txt`. What it needs of
MailCraft, and where each part stands:

| Needs | State |
|---|---|
| One release per version with Craft file names and `SHA256SUMS.txt` | The workflow above produces it; twenty-four have been published, v0.1.0 to v0.15.0 |
| An icon in the Craft style: an engraved animal in black ink and cream on one flat app colour, in the rounded tile (`rx` 112 of 512, the figure clipped 6 units in) | MailCraft's icon is its own instead (an envelope that is also a calendar page, on a blue tile): `cargo xtask icon` builds every size from `assets/app-icon/source/mailcraft.svg`. The launcher takes its 128 px PNG as it is |
| A row in the launcher's catalog (`crates/core/src/catalog.rs` in `storytold/craft-launcher`): id, name, tagline, what it is like, colours, `owner/repo`; for an app outside the organisation also its own reverse-DNS id and publisher (the "community apps" group) | A pull request on that repository, after the first release; the 128 px icon goes with it |

## What the installers do

- **Windows (`.msi`, WiX 5):** per-machine install into Program Files, a Start Menu shortcut, an
  App Paths entry, and the registrations that let the owner choose MailCraft in Settings › Default
  apps for `mailto:` links and `.eml`, `.ics` and `.vcf` files ("Open with" for `.mbox`). It never
  takes a type over from another program; only MailCraft's own `.mailcraft` opens with it by
  default. `mailcraft.exe` is a Windows program with no console window; `mailcraft-cli.exe` is the
  console program. The portable `.zip` holds the same two files and registers nothing.
- **Linux (`.deb`, `.rpm`, `.AppImage`, `.tar.gz`):** `/usr/bin/mailcraft` and `mailcraft-cli`, a
  desktop entry that offers MailCraft for `mailto:` links, messages, calendar files and contact
  cards, AppStream metadata and the icons. The binaries need glibc 2.35 or later.
- **macOS (the app in a disk image):** `Info.plist` declares messages, calendar files and contact
  cards, each as an alternative (`LSHandlerRank` Alternate), so MailCraft is offered in Open With
  and never takes a type over. There is no `mailto:` declaration yet: a link would arrive as an
  Apple event the app can't receive (#505).
- **One window per mailbox:** started a second time (the shortcut again, a link, a file from the
  file manager), MailCraft hands what it was started with to the window already open, which comes
  to the front, and exits (`apps/mailcraft/src/single_instance.rs`), so two windows never save
  over each other. No installer makes MailCraft the default for anything but its own
  `.mailcraft`: the owner chooses it in the system's settings.
- **Product identity:** the MSI's UpgradeCode and component GUIDs are MailCraft's own. Never copy
  them from or into a sibling Craft app (Windows would treat the two as one product).

## Building the packages on your own machine

Windows (needs the MSVC Rust toolchain, the Windows SDK and the .NET SDK):

```
dotnet tool install --global wix --version 5.0.2
wix extension add -g WixToolset.UI.wixext/5.0.2 WixToolset.Util.wixext/5.0.2
pwsh packaging/windows/package.ps1 -Arch x64
```

Linux (build on Ubuntu 22.04 so the result runs on newer systems; these are the packages the
release workflow installs):

```
sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
  libxrandr-dev libxi-dev libgl1-mesa-dev desktop-file-utils appstream zsync
# nfpm 2.47.0 from https://github.com/goreleaser/nfpm/releases, then:
packaging/linux/package.sh
```

Both write to `dist/release/`. Also: `packaging/macos/package.sh --arch universal`,
`packaging/linux/flatpak-bundle.sh` (after `package.sh`) and `packaging/web/package.sh`.

## The Rust toolchain

Every workflow that builds MailCraft (CI, the packages, the release, FreeBSD) uses one pinned Rust
version, **1.98.1**, not whatever `stable` is that day, so a release built again from its tag uses
the same compiler, with `Cargo.lock` pinning the crates and the actions pinned by commit. Fuzzing
alone uses nightly, as cargo-fuzz needs, and a dated one (`NIGHTLY` at the top of
`.github/workflows/fuzz.yml`), so its build cache's key changes only when the date does. A
maintainer moves it by hand, when moving the pinned Rust (or sooner, when `fuzz/`'s lock needs a
newer compiler): set it to a recent date whose `channel-rust-nightly.toml` lists
`x86_64-unknown-linux-gnu`, and run the Fuzz workflow on the pull request (changing `fuzz.yml`
fuzzes every target). The first weekly run after the merge writes the cache for the new date.
Moving to a newer Rust is a change of its own: replace the
version in `.github/workflows/ci.yml`, `package.yml`, `reproducible.yml` and `release.yml` together, and run
`cargo xtask ci` with it first. There is no `rust-toolchain.toml`: the workflows say the version,
and a contributor's own toolchain is theirs to choose (`rust-version` in `Cargo.toml` is the floor).

Every cargo command CI and the release run uses `--locked` (`cargo xtask` passes it on to the
commands it runs, and CI starts it with `cargo run --locked --package xtask`), so the lock that is
tested and audited is the one that is built. `audit.yml` runs cargo-deny every day, on the
workspace and on `fuzz/`'s own lock, and Dependabot alerts report known
vulnerabilities in crates. Crate updates are made by hand.

## Reproducible builds

The same source builds to the same bytes. The Reproducible build workflow
(`.github/workflows/reproducible.yml`, weekly and on demand) builds the Linux app and CLI twice,
from two checkouts in different folders, and fails when they differ. What makes it hold: one Rust
version for every build, `Cargo.lock` with `--locked`, actions pinned by commit, and the folders
a build runs in mapped to fixed names (`--remap-path-prefix`). To check a release yourself, build
its tag the same way and compare the SHA-256 with `SHA256SUMS.txt`. The packages around the
programs (the `.msi`, `.dmg` and AppImage) carry signatures and timestamps of their own, so it is
the programs inside them that compare.

### The browser build

The browser build is reproducible too, and the archive says what it holds. The same workflow builds
it twice (`packaging/web/package.sh` from two checkouts) and compares the archives. What makes it
hold: the tools are pinned (trunk 0.21.14, wasm-bindgen 0.2.129 which must be the one in
`Cargo.lock`, wasm-opt from binaryen version_123 by sha256; `package.yml` and `reproducible.yml`
name the same ones), trunk runs offline, the build folder, Cargo's and rustup's are mapped to fixed
names (`packaging/web/build.sh`), and the archive is made with sorted names, owner 0, time 0 and
`gzip -n` (GNU tar). The page has no inline script or style (`cargo xtask web-externalise` moves
trunk's start script into `init-<hash>.js`; the style sheet is `style.css`), so the site can send
a Content-Security-Policy. The build was loaded under the strictest one (`connect-src 'self'`,
`frame-ancestors 'none'`, in `packaging/web/README.md`); the sample `_headers` and `.htaccess` send a
looser default (`connect-src 'self' https:`, no `frame-ancestors`) so JMAP servers on other
origins and iframe embedding keep working.

`manifest.json`, made by `cargo xtask web-manifest <folder> --version <version>` (`--check`
changes nothing and fails on a file the manifest doesn't list, a listed file that is missing or
changed, or a manifest that isn't what the files give; the web job runs it), is indented JSON with
a final newline (`files` first, then `version`):

```json
{
  "files": {
    "NOTICE": "<sha256>",
    "index.html": "<sha256>",
    "mailcraft-web-<hash>_bg.wasm": "<sha256>"
  },
  "version": "0.18.0"
}
```

`files` holds every file of the folder except `manifest.json` itself, by path relative to the
folder (`/`-separated), sorted by path, each with its lowercase hex SHA-256. The draft's notes end
with `Web build manifest SHA-256:` and the SHA-256 of `manifest.json` itself. To check a release:
check out its tag, run `bash packaging/web/package.sh` on Linux with the tools above (the Rust
version of `.github/workflows/reproducible.yml`), and compare the SHA-256 of the new
`dist/release/mailcraft-web-<version>.tar.gz` with `SHA256SUMS.txt`, or only the manifest's
(`sha256sum mailcraft-web-<version>/manifest.json`) with the notes. A host that serves the files
makes `manifest.json` again if it changed or added a file (`cargo xtask web-manifest`), checks the
folder against it (`--check`), and signs it last with its own key (for example
`minisign -S -m manifest.json`, giving `manifest.json.minisig`). The signature is no listed file:
it is kept out of the folder whenever the manifest is made or checked.

## What has been checked, and what has not

Checked on 2026-10-12, on a Windows 11 machine and an Ubuntu 22.04 WSL distribution:

- `package.ps1 -Arch x64` builds `mailcraft-<version>-windows-x64.msi` and the portable zip; the
  MSI was read back (identity, files, shortcut, registrations) and unpacked; the program in it is
  a GUI program and the CLI answers `--version`.
- `package.sh` builds the AppImage (with `.zsync`), `.deb`, `.rpm` and `.tar.gz`; the `.deb` was
  installed on a bare system, the CLI ran on the sample mailbox, the window started under a
  virtual X server, answered the control channel and drew itself, and the package uninstalled.
- Found and fixed on the way: the MSI carried WordCraft's UpgradeCode and component GUID; on X11
  the window needs `libxkbcommon-x11`, which the packages did not ask for; the desktop entry
  could not receive a `mailto:` link (`%F`) and named two main categories.

Since then, on GitHub's runners with every release: the x64 MSI is installed, checked and
uninstalled, the x86_64 and aarch64 `.deb` installed, started and removed, and the `.dmg` checked;
the x86 and arm64 Windows builds, the Flatpak bundles and the FreeBSD tarball are built.

Not checked yet: the x86 and arm64 Windows installers, the Flatpak and the FreeBSD tarball
installed and run on a machine of their own; macOS on a real Mac (and it has no DMG artwork yet:
`packaging/macos/dmg/README.md`); signing. On
macOS, `mailto:` links are handed to the program (`CFBundleURLTypes`, #514), not yet tried with
a release build. On Linux a
sign-in remembered in the Secret Service across a restart is still to be seen on GNOME and KDE,
and in the Flatpak (which is granted `org.freedesktop.secrets` for it).
The Flatpak is also granted `org.kde.StatusNotifierWatcher` (and nothing wider) so Close to system tray can register its icon, which there owns no bus name of its own (#1443); to be tried on a desktop with a tray.

## Revision history

| Date | Change |
|---|---|
| 2026-12-23 | Dependabot opens one grouped pull request for actions and none for crates: its alerts cover crates, not actions pinned by SHA |
| 2026-12-23 | patch: the status line names v0.19.0; an API edit of the draft names its tag, or GitHub replaces it |
| 2026-12-22 | B11: The GPG key: signing the .deb files and `SHA256SUMS.txt` |
| 2026-12-22 | The published files are checked by the Release artifact checks workflow; the wording on CASA no longer says every requirement is met; which files are signed |
| 2026-12-22 | The GPG key: why it is ed25519, and when to look again |
| 2026-12-22 | The dry run rehearses the GPG signing with a throwaway key |
| 2026-12-19 | #984: Google desktop OAuth release readiness done for MailCraft's registration; repeat for re-verification and yearly CASA revalidation |
| 2026-12-19 | patch: macOS declares `mailto:` (`CFBundleURLTypes`) and hands such a link to the program (#514) |
| 2026-12-15 | minor: before every release a maintainer reads the CASA requirements against the release commit; Google readiness meets them whether or not Google asks for an assessment |
| 2026-12-14 | patch: the status line names v0.18.0 and the Windows signature |
| 2026-12-13 | #1525: the browser build, its manifest.json of file hashes and its archive are built twice and compared; the manifest's SHA-256 goes in the release notes; the page has no inline script or style, and the sample headers carry a Content-Security-Policy |
| 2026-12-10 | #2606: the release gate runs under the macOS runner's Bash 3.2 (`cargo xtask workflows` checks the scripts it runs); notes edited in the earlier draft while a run uploads are kept: that draft stays and the run fails, to be re-run |
| 2026-12-10 | #2606: a release run never deletes an earlier draft: its new draft carries the earlier notes and is named apart, and the summary asks the maintainer to compare, delete the earlier one by hand and rename the new one (replaces keeping the earlier draft only when its notes were edited during the run) |
| 2026-12-09 | #2606: a release starts by hand on `main` (`kind=release`, the allow-list in `packaging/ci/release-gate.sh`, compared without regard to case, and an optional `sha`), not by a pushed tag; each signing job waits for a required reviewer of the `release` environment, which accepts `main` only; only CI's own `ci-ok` on the commit counts; the draft has no tag until an admin publishes it, each run makes a new draft by id and keeps the earlier draft's notes, its notes are built from the fragments, the run's artifacts are deleted once the draft holds the files (kept when Android failed); the repository settings and the order to change them; the notes and document rows go into the repository in a pull request after Publish |
| 2026-12-09 | The Android release build leaves out the screenshot-test plugin, resolves Gradle plugins with up to three tries and keeps a `--info` log of a failed build |
| 2026-12-09 | The Android release is on again from 0.17.0; the first Play build goes up by hand |
| 2026-12-08 | Twenty-five releases published, v0.1.0 to v0.16.0, in the status line and the checklist |
| 2026-12-07 | Fuzzing uses a dated nightly (`NIGHTLY` in `fuzz.yml`); who moves it, how, and when its build cache follows |
| 2026-11-29 | Twenty-four releases published, v0.1.0 to v0.15.0, in the status line and the checklist |
| 2026-11-22 | Twenty-three releases published, v0.1.0 to v0.14.0, in the status line and the checklist |
| 2026-11-20 | The Android jobs in `release.yml` are kept off by the repository variable `ANDROID_RELEASE` instead of `if: false`, which actionlint refuses |
| 2026-11-19 | Android left out of releases for now: `release.yml`'s `android` and `android-e2e` jobs are off |
| 2026-11-16 | MB4.2: the Android release (signed APK in the release, signed AAB to Play's internal track with our own uploader, `cargo xtask play-upload`, which `cargo xtask workflows` lets run beside the Play key alone), its secrets, each version and release candidate its own rising Android version code (`cargo xtask version-code`), and platform markers on release-note fragments |
| 2026-11-16 | Tagging a merge commit on its pull request's `ci-ok` holds for a pull request that ran the whole suite (the release's always does); otherwise wait for CI on `main` |
| 2026-11-15 | Releases published: twenty-two, v0.1.0 to v0.13.0 |
| 2026-11-10 | Keep paused non-Windows jobs behind an unset, exact-true repository opt-in compatible with workflow lint; changing scope still requires the owner's instruction. |
| 2026-11-10 | Restrict fork application CI and release artifacts to Windows by explicit owner instruction; preserve other platform recipes in a paused state. |
| 2026-11-10 | Preserve the prepared numeric release and runtime input identities while refreshing generated draft outputs. |
| 2026-11-09 | patch: pin the unpublished native input's numeric asset identity before the final source commit; bind final draft source/notes before tagging, fetch before compiling with read-only repository permissions, and retain canonical source-hash bytes |
| 2026-11-09 | minor: fork checksum trust, selected Windows x64 native runtime handoff, and final portable/MSI release preparation |
| 2026-11-07 | AU3-04: release programs are built in jobs without signing material and handed on by digest; the jobs that sign never run cargo or a built program, the programs are run in check jobs without secrets, the checksums are signed with OpenSSL, and `cargo xtask workflows` checks the shape |
| 2026-11-06 | Pull requests leave status lines alone; the release pull request sets each one from the rows it joins in |
| 2026-11-04 | The rows of the documents' revision histories and of the progress log are fragments, `docs/log.d/<document>/{revisions,progress}/<name>.md`, joined into their tables by `cargo xtask docs-log --write` in the release's pull request, beside the release notes' |
| 2026-11-04 | #232: require a matching release registration pair, retain only a public client-ID option, and check primary-address and alias behavior |
| 2026-11-03 | #232: reconcile Google desktop setup, explicit conversion, credential boundaries and verified acceptance scope with current main; retain public release requirements |
| 2026-11-02 | The merge commit of an up-to-date pull request is tagged at once, on its pull request's `ci-ok`, without waiting for CI on `main` |
| 2026-11-01 | The dead link to the shared release playbook is gone: this file is the recipe |
| 2026-10-31 | The launcher's icon row: MailCraft's own icon, rendered from `assets/app-icon/source/mailcraft.svg` |
| 2026-10-26 | #497: macOS copies don't install updates by themselves until the builds are signed with a Developer ID and notarized (`MAC_SELF_INSTALL`); a copy that can't write to its own folder is told of new versions only |
| 2026-10-26 | #505: the macOS bundle's file types, one per kind and never the default; the hand-over brings the window to the front |
| 2026-10-26 | #464: Fixes and What's new lines are fragments, `packaging/release-notes.d/{fixes,new}/<issue>.md`, joined into the notes by `cargo xtask release-notes --write` before tagging, so pull requests don't conflict over the notes; `cargo xtask ci` checks they join |
| 2026-10-24 | Release notes open with **MailCraft <version> in short**, a headline list, before What's new and Fixes; the announcement in #11 uses it |
| 2026-10-23 | A tag builds and signs only from `main` with a passing `ci-ok`; compile and sign in separate steps; WiX checked by hash; no build cache in release builds; `--locked` everywhere; a daily cargo-deny run and Dependabot for crates |
| 2026-10-21 | Step 6: each release announced to the testers in #11, and new sign-ups added to its table |
| 2026-10-21 | Release notes: a Fixes section, each fix's issue linked in full for the website's changelog; checked against what merged since the last tag |
| 2026-10-20 | Build provenance attached to each release as `mailcraft-<version>.intoto.jsonl` |
| 2026-10-20 | Reproducible builds: the Linux app and CLI built twice in different folders and compared, weekly |
| 2026-10-20 | One pinned Rust version, 1.98.1, for CI, the packages and the release |
| 2026-10-19 | v0.5.0, the first release signed with MailCraft's own release key |
| 2026-10-19 | A leaked release key: copies already out trust both keys for good; moving to the spare, a release that drops the leaked key, owners told to update by hand and check what they download |
| 2026-10-18 | How a copy that updates itself installs a release (Windows Installer, the disk image, the AppImage), what the packages must keep for it, and `DISABLEAUTOMATICUPDATES=1` |
| 2026-10-18 | MailCraft's own release signature: `SHA256SUMS.txt.sig` made in the `release` environment with `MAILCRAFT_RELEASE_KEY`, `cargo xtask release-key new` and `sign`, `packaging/sign-sums.sh`; the dry run's checksums |
| 2026-10-16 | Status as it is: v0.1.0 to v0.4.1 published by `release.yml` and `package.yml`, unsigned; riscv64 and the Flathub manifest out of the table (neither is built); what the runners check on every release |
| 2026-10-16 | Signing secrets in the protected `release` environment, used only for a pushed version tag; dry runs unsigned with no secrets; the workflow makes a draft that a maintainer publishes |
| 2026-10-16 | Pinned build tools (version and sha256) and build provenance for every release file |
| 2026-10-15 | Linux packages: the Secret Service for remembered sign-ins (the Flatpak may talk to `org.freedesktop.secrets`; the .deb and .rpm suggest a keyring); what is still to be checked |
| 2026-10-12 | First local builds of the Windows and Linux packages; installer identity, file types and `mailto:`, one window per mailbox, X11 dependency; what is and is not checked |
| 2026-10-12 | A release workflow of MailCraft's own (tag-triggered, standard runners), FreeBSD script, release notes; what ArtCraft Launcher needs |
| 2026-10-11 | First version |
