# nex-android

The nex Android app. The phone runs only nex's window. Every pane works on an ssh host, such as
your home server, and nothing else runs on the device. This crate just wraps nex as the shared
library NativeActivity loads (`android_main`). The code for the Android build itself is in
`src/platform/android/` and `nex::android_main` (`src/lib.rs`).

## Status

The port is happening in milestones (see the plan in the PR):

1. **The app starts** *(done)*: the APK installs and opens to the connect screen.
2. **ssh** *(this one)*: on the first connection you type your password once. The app then
   makes a device key, adds it to `~/.ssh/authorized_keys` on the server with an expiry date
   (`device-key-days`, 30 by default), and logs in with that key from then on. Every pane's
   shell is a `nex-host` session on the server, so it survives switching apps and network
   changes: the pane reconnects and the screen comes back.
3. *(on hold)* Touch typing: an extra-keys bar (Esc, Ctrl, Tab, arrows), keeping the terminal
   above the keyboard, and drag to scroll.
4. The Agents, Changes and Files panes over the same connection.

## The wallpaper

With `background-style = wallpaper` the home-screen wallpaper shows behind nex's panes. On
Android 12 and newer the system also blurs it (40 dp), unless it has turned window blurs off:
in battery saver, with Developer options → "Disable window blurs", or on a device that doesn't
support them. Panes then take a stronger tint. To check: the wallpaper (not the launcher's
icons) shows behind the window and is blurred; turning battery saver on makes it sharp at once,
and turning it off blurs it again; `background-style = solid` hides it.

## Links

`nex://agent/<host>/<agent-id>` opens nex on an agent's pane. Android offers nex for these
links anywhere on the phone: a notification, a browser, a chat app, a home-screen widget.

- `<host>` names the machine: `devbox`, `jr@devbox`, or `jr@devbox:2222` off port 22. Any of
  its names works, whatever the connect screen says: its short name (`devbox` for
  `devbox.example.ts.net`), its full name, the hostname it gives itself, or one of its
  addresses, case aside. At login nex asks the host for its hostname and addresses
  (`uname -n`, `hostname -I`) to know them. A user or port in the link must be the app's.
- `<agent-id>` is the agent's `nex-host` id, as `nex-host ls` prints it (`81ed8fb6`).
- Both parts may be percent-encoded (`jr%40devbox`).

For example, `nex://agent/devbox/81ed8fb6`. On a link, nex connects to the host if it isn't
connected yet, with the usual prompts (a password, trusting a new host). It shows the Agents
pane, then opens the agent's pane, as tapping its card does. When the link can't be read, the
app is connected to another host, or the host has no such agent, a toast says so. A link to
`local` is refused, since no agents run on the phone itself. A link to an agent that has only
just started waits for the host's next list of agents (it sends one at least every 15 s) before
saying the agent isn't there. Links need `ssh-agents` on (the default); with it off, a toast
says so.

How the app gets the link: the activity is `NexActivity` (`java/NexActivity.java`), a
NativeActivity that keeps a new intent (`onNewIntent`, which NativeActivity itself ignores) and
hands it to nex. On a cold start nex reads the intent that started the activity. Everything else
happens in Rust (`src/platform/android/links.rs`). A reopen from recent apps opens no link, and
neither does a reopen after Android ended nex's process (the activity then comes back with the
intent it first started with, which `NexActivity` drops). Every link taken or dropped is logged
with the reason: `adb logcat -s nex` shows lines starting `nex: links:`.

## Building

Build on a computer with the Android SDK; you can't build it on the server the phone connects to.
You need:

- Rust, with the Android target. Run this in the repository folder, so the target goes to the
  toolchain `rust-toolchain.toml` pins (1.88.0) rather than your default one:
  `rustup target add aarch64-linux-android`
- The Android SDK, with a platform (API 34) and build-tools installed, plus the NDK (r26 or
  newer). Android Studio's SDK Manager can install all of these. Otherwise use
  `sdkmanager "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"`.
- These environment variables:
  ```sh
  export ANDROID_HOME=$HOME/Android/Sdk                # wherever the SDK is
  export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/26.3.11579264
  ```
- cargo-apk: `cargo install cargo-apk`
- A JDK (`javac`): `build.rs` compiles the app's bit of Java (the view the on-screen keyboard
  types into, `src/platform/android/java/`) with it and the SDK's `d8`.

The app installs `nex-host` on the server itself, so it has to carry a build of it for your
server's kind of machine. Build that first. `build.rs` picks it up, and the APK build warns if
it's missing (again run in the repository folder, so the target goes to the pinned toolchain):

```sh
rustup target add x86_64-unknown-linux-musl            # an x86_64 server; aarch64-… for ARM
cargo build -p nex-host --release --target x86_64-unknown-linux-musl
```

If the server already has the same nex-host in `~/.nex/bin` (version and protocol, see
`~/.nex/bin/nex-host --version`), nothing is installed.

Then, from the repository root, with the phone plugged in and USB debugging on:

```sh
# Newer phones use 16 KB memory pages and warn about a library linked for 4 KB ones.
# cargo-apk ignores target-specific rustflags, so this has to be plain RUSTFLAGS.
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
nex-android/build-apk.sh --install    # build a debug build and install it
adb logcat -s nex RustStdoutStderr    # nex's messages and any panic
```

`nex-android/build-apk.sh` without `--install` only builds the APK, in
`target/debug/apk/nex.apk`, and `adb install -r target/debug/apk/nex.apk` installs it.

Build through the script, not `cargo apk build` or `cargo apk run`. The app's activity is
`NexActivity` (`java/NexActivity.java`), a NativeActivity that hands nex the links tapped
while it runs. cargo-apk can't put Java into an APK, so the script runs `cargo apk build`,
compiles that class to `classes.dex`, adds it to the APK, then zipaligns it and signs it again
with the same key (`zip`, and the SDK's `d8`, `zipalign` and `apksigner`). An APK without the
class would crash at launch, so `nex-android/build.rs` stops a plain `cargo apk build` or
`cargo apk run` with an error that points here.

A debug build is slow to draw. For a fast one, build with `--release`. It then wants a
signing key. Make one once:

```sh
keytool -genkey -v -keystore ~/.android/nex-release.jks -alias nex -keyalg RSA -keysize 2048 -validity 10000
```

and point the script at it with environment variables (cargo-apk's own), so it doesn't end
up in `Cargo.toml`:

```sh
export CARGO_APK_RELEASE_KEYSTORE=~/.android/nex-release.jks
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=...
nex-android/build-apk.sh --release --install
```

## What to check on the phone (milestone 2)

1. **First connection.** Fill in server, port and user, then tap Connect.
   - It asks for your password. After you type it, it shows the server's key fingerprint.
   - Compare the fingerprint with `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the
     server, then tap Trust and connect.
   - Pasting works in every field: long-press it and tap Paste. Text copied in another app
     comes in.
   - A shell opens.
   - On the server, `~/.ssh/authorized_keys` ends with an `expiry-time="…" ssh-ed25519 … nex-device-…`
     line. Hosts with OpenSSH older than 8.7 get the line without `expiry-time`.
2. **Typing.** Tapping the terminal brings up the keyboard, and what you type reaches the
   shell, swipe (glide) typing included. A round keyboard button sits in the bottom-right
   corner, above the keyboard when it's up, on terminals and on the Agents tab:
   - Tap it to put the keyboard away or bring it back. Put away (by the button, the back
     gesture or the keyboard's hide key), the keyboard stays down.
   - Drag it as a joystick to send arrow keys. They repeat while you hold, faster the further
     you push.
   - Double-tap it to arm Ctrl for the next key. Double-tap, then `c`, sends `^C`.
     While it's armed, the focused pane's × is a pin (like holding Shift on a desktop), and
     tapping a link in the focused pane opens it in the phone's browser (like Ctrl+click).
   There's no Esc key yet (milestone 3, on hold).
3. **Next launch.** Close the app from the recents screen and open it again. It connects
   without asking for anything, and the shell you left open comes back as it was.
4. **Switching away.** Leave the app for a few minutes, or turn Wi-Fi off and on, then go back.
   - The pane says it lost the connection and is reconnecting.
   - Then the screen comes back.
   - A command that was running (`top`, say) is still running.
   - The same after locking the phone (power button) and unlocking it: the pane is live
     again within a few seconds (`adb logcat -s nex` shows the reconnect).
5. **New tabs.** The app stays in portrait with the tabs along the top. The new-tab button
   there opens another shell. Closing a pane ends its
   shell: `~/.nex/bin/nex-host list` on the server no longer shows it.
6. **No panics.** `adb logcat -s nex` shows none.

## What to check on the phone: downloading a file

1. Open a Files pane on the host and long-press a file. The menu has **Download to phone**
   (not for a folder). Pick it: the action bar shows "Downloading “…”" with a progress bar,
   then "Saved “…” to Downloads".
2. The Files app (or Downloads) shows the file, byte for byte the same as on the host
   (`sha256sum` there; compare with a checksum app or `adb shell sha256sum /sdcard/Download/…`).
3. Download the same file again: it arrives as "name (2).ext", and the first one is still there.
4. Properties of a file has a **Download** button that does the same.
5. Cancel during a big download: nothing half-written stays in Downloads.
6. A file you can't read on the host (`chmod 000`) says "Permission denied on the host".
7. On Android 10 or older the save is refused, and the action bar says why.

The same thing runs on a desktop with `nex --remote=you@server`, which is quicker for checking
the server side.

## What to check on the phone: pasting an image

1. Take a screenshot, open a terminal pane and bring up Gboard. Its clipboard suggestion
   offers the screenshot: tap it. A toast says "Uploading image to …", then "Uploaded to …",
   and a path like `/tmp/nex.Ab12Cd/Screenshot_….png` is typed. `file` on it there says PNG,
   and its size matches the phone's copy.
2. In Photos, copy a photo (Share → Copy, or the copy button) and paste it the same way: a
   `.jpg` arrives, named as in Photos.
3. In Chrome, long-press an image and pick **Copy image**, then paste it: it arrives with its
   own format (often `.webp` or `.png`).
4. Copy text and an image together (or copy an image right after text in an app that offers
   both): the image is uploaded, not the text, as on desktops.
5. A large image (a 20+ MB photo): the app keeps drawing and taking input while it uploads.
6. With Claude Code running in the pane, paste a screenshot: Claude Code reads the path.
7. Against a host with an older nex-host: pasting works the same (nothing new runs there but
   `sh`, `mktemp` and `cat`).
8. With `ssh-upload = false` in the config, pasting an image says it's off.

If a step fails, send the `adb logcat` output from around that moment.

## What to check on the phone: links

Replace `<host>` and `<id>` with your host as the app names it and an agent id from
`nex-host ls` on it.

1. **Cold start.** Close nex from the recents screen, then run
   `adb shell am start -a android.intent.action.VIEW -d "nex://agent/<host>/<id>"`. nex opens,
   connects, shows the Agents pane, then the agent's pane.
2. **Warm start.** With nex open on another tab, run the same command with another agent's
   id. nex switches to that agent. Run it again with nex in the background (press Home first):
   nex comes to the front on the agent.
3. **From the shade.** Post the link in a notification or a chat message. Tap it with nex in
   front and with nex in the background.
4. **Not connected yet.** Open a link right after a fresh install, or with an expired key. The
   connect screen shows, filled in with the link's host, and asks for the password. Once
   you're logged in, the agent opens.
5. **Bad links.** `nex://agent/<host>/nosuchid` says "No agent nosuchid on <host>".
   `nex://agent/otherhost/<id>` says nex is connected to another host. `nex://agent/<host>`
   says the link names no agent. None of them crash, and `adb logcat -s nex` shows no panic.
   Each line of `adb logcat -s nex` starting `nex: links:` says what became of a link.
6. **The launcher still works.** The app icon opens nex as before, and reopening from recents
   doesn't jump back to the last linked agent. In particular: start nex from its icon, open a
   link while it runs, put nex in the background, kill it
   (`adb shell am kill io.github.jramirez_codes.nex`), then reopen it from recents. It opens
   without jumping to that agent.
7. **After nex closed its window.** Close the last tab, so nex ends its window and the
   process stays cached. Then tap a link: nex opens on that agent.
8. **After Android killed nex.** Open a link to agent A, then kill the process
   (`adb shell am kill io.github.jramirez_codes.nex` with nex in the background). Tap a link to
   agent B: nex opens on B, not A. Kill it again and open nex from the launcher: it opens
   without jumping to A or B.
9. **The same link twice.** With nex running, open a link, go to another tab, then open the same
   link again: nex goes back to that agent both times.
10. **Any name of the host.** Connected as `devbox.example.ts.net` (or by address), open
    `nex://agent/devbox/<id>`, then the same with the hostname the machine gives itself and
    with its address: each opens the agent, as tapping its card does.
