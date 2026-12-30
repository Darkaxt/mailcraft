# Building and testing the Android app

> **Last reviewed:** 2026-11-17 · **Last updated:** 2026-11-26 · **Change:** minor

The Android app (`apps/mailcraft-android`) is a Gradle project over the Rust library of
`crates/mobile`, which `cargo-ndk` builds; the Kotlin bindings are generated from that library at
build time ([architecture.md](architecture.md)). It needs the Android SDK (`ANDROID_HOME`) with
`platforms;android-36`, `build-tools;36.0.0` and `ndk;28.2.13676358`, the Rust targets
`aarch64-linux-android` and `x86_64-linux-android`, `cargo install cargo-ndk --version 4.1.2`, and
Java 21 for the screenshot tests (the app targets 17).

## Every change

`cargo xtask mobile` is what CI's `android-app` job runs: the debug and release builds, Android Lint
and detekt as errors, the unit tests, the screenshot tests (`verifyPaparazziDebug`; after a change
to a screen, `./gradlew recordPaparazziDebug` draws them again), the licences of what ships and
the check that no Google Play Services or Firebase is in it. From `apps/mailcraft-android`, the
Gradle tasks run one by one too: `./gradlew testDebugUnitTest detekt lintDebug verifyPaparazziDebug`.

## How long Send/Receive takes

The app writes a line to the device's log for each part of Send/Receive: an account's mail run
(its account number, how long it took, how it ended, whether it read every folder, and the time
and requests of each phase), each calendar-and-contacts or to-do job, how long a pull to refresh
waited for its mail, and each round. The lines hold numbers, account numbers and fixed words only,
never an address, a folder's name, a subject, a link or a token. Read them with
`adb logcat -s MailCraftSync`.

A pull to refresh in one account's folder brings that account's mail, its Outbox included, and the
spinner stops once that mail is in; a search of every account brings every account's. The
calendar, to-dos and contacts that follow don't hold the spinner: they go on as they do between
rounds. A pull while a round is under way puts the account first in that round's line, unless it
is running already; when a background run's time runs out, the accounts a pull asked for that
are still in line stay there. A pull in a shared mailbox's folder brings the account it belongs
to. A background run that comes while a pull runs adds the other accounts to the round, so it
brings all of them as before.

## Test builds of the fork

A build that goes onto a phone before a release is a release candidate of the next version, so its
version code is above the last build's and below the release's. *Actions › Android end to end › Run
workflow* takes the version (`0.19.3-rc.1`) and keeps the unsigned APK as the `android-unsigned`
artifact. It is signed off CI, with the same key as the releases:

```bash
packaging/android/sign-test-build.sh <unsigned.apk> <signed.apk> <keystore> <alias> <password file>
```

The script prints the package, the version code and the certificate; the certificate must be the same
for every build, or Android refuses the update.

## End to end

One instrumented test (`app/src/androidTest/.../EndToEndTest.kt`) runs the whole app on an
emulator against the Graph stand-in: it adds an account and signs in, asks for Send/Receive until it
brings the Inbox, opens a message and finds its body, writes an answer and sends it, checks that the
stand-in has it in Sent Items, and makes a meeting two minutes away whose reminder the system then
raises as a notification. In between it folds and unfolds the window (`Folds.kt`: the sizes of a
foldable's cover and inner screens, by `wm size`) while a message is open, a reply is half written, a
file is being attached, the reply is on its way, the list is scrolled and a search runs. Everything
has to be where it was, in the same window, with the reply sent once and no message asked for again.
A second test adds a mail account with a password (IMAP and SMTP): its address, the servers found for
it and the password, then the Inbox, an answer sent, and that answer arriving as new mail. They take a
few minutes once the app is built. CI runs them every week, by
hand (Actions › Android end to end) and from the release workflow, never on a pull request
(`.github/workflows/android-e2e.yml`).

Nothing reaches Microsoft or any real account. The test needs a build made with
`-Pmailcraft.e2e=true`, which builds the Rust library with its `e2e` feature (for the emulator's
x86_64 alone): that library sends the sign-in's token endpoint and every call to Microsoft Graph to
the stand-in on the device's own loopback address, `127.0.0.1:8780`, and names the sign-in page at
`https://stand-in.invalid`, a name that is never found. The test plays that page: it takes the
app's start of it before any browser sees it and comes back to the app's port on the device, as the
browser would (the fork's app takes a sign-in back on `http://localhost:<port>`, as on Windows, and
claims no address scheme). The library looks up no domain's mail servers either: every address
is found at the stand-in's IMAP and SMTP servers, `127.0.0.1:8781` and `8782`, the one address such
a build signs in to without TLS. A build with that property refuses to make a release app, and
without it the test is skipped and nothing of the seam is built.

To run it on your own computer, on an emulator (not a phone of yours: the test adds an account and
leaves notifications):

```bash
# Once: an x86_64 emulator image and a device for it.
sdkmanager "emulator" "system-images;android-35;aosp_atd;x86_64"
echo no | avdmanager create avd -n mc-e2e -k "system-images;android-35;aosp_atd;x86_64" -d pixel_6

# The emulator, and the stand-in with the run's data (in two other terminals).
emulator -avd mc-e2e -no-snapshot -no-audio
cargo run -p mailcraft-net --features stand-in --example standin -- --port 8780 --e2e

# The emulator's 127.0.0.1:8780 to 8782 are this computer's; then the tests, on the emulator alone.
for port in 8780 8781 8782; do adb -s emulator-5554 reverse tcp:$port tcp:$port; done
cd apps/mailcraft-android
ANDROID_SERIAL=emulator-5554 ./gradlew -Pmailcraft.e2e=true connectedDebugAndroidTest
```

`ANDROID_SERIAL` keeps Gradle to the emulator when a phone is connected too. Start the stand-in
afresh for each run: it keeps what the last run sent. The app is uninstalled after the run, so the
next starts with no account. A failure leaves its report in
`app/build/reports/androidTests/connected/`.

Until the phone brings calendars down from the server (the shared host's calendar run), the
meeting of the reminder step is made on the phone through `calendar.new`, as the calendar's editor
makes one, and not taken from the stand-in.

## Panes and folding

What stands side by side depends on the window's size and on the fold Android reports, never on the
device's name (`Screen.kt`): folders, list and message; list and message with the folders in a
drawer; or one at a time. Larger text asks for wider panes. Half folded, each half holds one of them,
and nothing lies across the hinge (`PaneLayout.kt`); with nothing selected the folders take the
message's half. Where a fold leaves one side too small to use, the whole app stands on the other
(`Screen.beside`). Dialogs, menus, sheets and pickers are opened
through `HingeWindows.kt` and `DatePickers.kt`, which keep them on one side: use those for new ones.
What is said above the app has a bounded room (`NoticeRoom.kt`); where that would leave a list no room it
is one line that opens all of it. Where a pane is low for its text's size, what stands above a list
scrolls with it (`headStays`, `UnderHead`): both go by the room there is, not by a kind of window.
The window is not rebuilt when it folds, turns or changes size (`configChanges` in the manifest).
`PanesTest.kt` checks the rules and `FoldScreenshotTest.kt` draws each case.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-28 | minor | The fork: panes by window size and fold, and the folds in the end-to-end test |
| 2026-11-26 | minor | #1981: the Send/Receive timings in the device log (`adb logcat -s MailCraftSync`), and what a pull to refresh brings and waits for |
| 2026-11-17 | minor | MB3.15: how the app is built and checked, and the end-to-end run on an emulator against the Graph stand-in |
