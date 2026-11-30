//! The shell scripts run on the host: setup, nex's `~/.asoundrc` block, and the PipeWire and
//! ALSA sessions.

use crate::remote::audio;
use crate::remote::mic::{BLOCK, END_MARK, MARK, NODE};

/// Picks the mode and gets the host ready for it. Prints `pipewire`, `ok` (ALSA, block added
/// to `~/.asoundrc`), `not-linux` or `no-alsa`.
///
/// With PipeWire, ALSA's default already goes to PipeWire, so an `~/.asoundrc` block (left by
/// an earlier nex) would take it away again: it comes out. Each step that can stop early runs
/// in a subshell, so its `exit` doesn't end this script.
pub(super) fn setup_script() -> String {
    format!(
        r#"[ "$(uname -s)" = Linux ] || {{ echo not-linux; exit 0; }}
if command -v pw-cat >/dev/null 2>&1 && command -v pw-link >/dev/null 2>&1 \
  && command -v pw-metadata >/dev/null 2>&1 && pw-link -o >/dev/null 2>&1; then
  ( {remove} ) || exit 1
  echo pipewire
  exit 0
fi
alsa=
for d in /usr/lib /usr/lib64 /lib /lib64 /usr/lib/*-linux-gnu /lib/*-linux-gnu /usr/local/lib; do
  [ -e "$d/libasound.so.2" ] && {{ alsa=1; break; }}
done
[ -n "$alsa" ] || {{ echo no-alsa; exit 0; }}
( {install} )"#,
        remove = remove_script(),
        install = install_script(),
    )
}

/// Adds nex's block to `~/.asoundrc` (once) and makes `~/.nex`. Prints `ok`.
///
/// The block makes capture from the default device read raw audio, in the wire format, from
/// `~/.nex/mic.fifo`; `plug` converts it to whatever a program asks for. Playback goes to
/// `sysdefault`, the card's own default, as it would without the block.
pub(super) fn install_script() -> String {
    let block = format!(
        r#"{MARK}: capture from the default device reads the microphone of
# the nex window you're ssh'd in from. Remove through the end line, or use "Stop sharing microphone".
pcm.!default {{
  type asym
  playback.pcm "sysdefault"
  capture.pcm "nex_mic"
}}
pcm.nex_mic {{
  type plug
  slave {{
    pcm "nex_mic_fifo"
    format S16_LE
    rate {rate}
    channels 1
  }}
}}
pcm.nex_mic_fifo {{
  type file
  slave.pcm "null"
  file "/dev/null"
  infile "$HOME/.nex/mic.fifo"
  format "raw"
}}
{END_MARK}"#,
        rate = audio::RATE
    );
    // The here-document's delimiter is unquoted, so `$HOME` is written out as the path.
    format!(
        r#"mkdir -p "$HOME/.nex" && chmod 700 "$HOME/.nex" || exit 1
rc="$HOME/.asoundrc"
if ! grep -qsF '{MARK}' "$rc"; then
  [ -s "$rc" ] && printf '\n' >> "$rc"
  cat >> "$rc" <<NEX_EOF || exit 1
{block}
NEX_EOF
fi
echo ok"#
    )
}

/// Ends any waiting sessions whose ssh is gone (still blocked opening the FIFO), and takes
/// nex's block out of `~/.asoundrc` (keeping the file itself, and removing it only if nothing
/// else was in it), and any FIFO left behind.
pub(super) fn remove_script() -> String {
    format!(
        r#"for p in "$HOME"/.nex/mic.wait.*; do
  [ -f "$p" ] || continue
  pid=$(cat "$p")
  [ -n "$pid" ] && grep -qs mic.fifo "/proc/$pid/cmdline" && kill -9 "$pid" 2>/dev/null
  rm -f "$p"
done
rm -f "$HOME/.nex/mic.fifo"
rc="$HOME/.asoundrc"
[ -f "$rc" ] || exit 0
grep -qsF '{MARK}' "$rc" || exit 0
awk 'index($0, "{MARK}") == 1 {{ skip = 1 }} !skip {{ print }} index($0, "{END_MARK}") == 1 {{ skip = 0 }}' "$rc" > "$rc.nex" || exit 1
cat "$rc.nex" > "$rc" && rm -f "$rc.nex"
grep -q '[^[:space:]]' "$rc" || rm -f "$rc""#
    )
}

/// The PipeWire session: see the module comment. Makes nex's node the configured default
/// source while it runs, and puts back the one before it when it ends.
///
/// It ends when its input does (nex stopped, or the connection dropped). `pw-cat` alone
/// wouldn't: at the end of its input it waits for what it has queued to be played, which
/// never happens while nothing records. So `cat` feeds it through a FIFO, and its end ends
/// the script, `pw-cat` with it.
///
/// `node.always-process` keeps PipeWire reading the node while nothing records, so what was
/// still on the way when a program stopped is played to no one, not to the next program.
/// `--latency 20ms` makes `pw-cat` read 20 ms at a time: at its default, 100 ms, each read
/// could take more than the cushion holds.
pub(super) fn pipewire_script() -> String {
    format!(
        r#"key=default.configured.audio.source
prev=$(pw-metadata 0 "$key" 2>/dev/null | sed -n "s/.*key:'$key' value:'\(.*\)' type:.*/\1/p")
case $prev in *'"{NODE}"'*) prev= ;; esac
d="$HOME/.nex"
mkdir -p "$d" && chmod 700 "$d" || exit 1
a="$d/mic.audio.$$"
rm -f "$a"
mkfifo -m 600 "$a" || exit 1
mon= pc=
finish() {{
  kill $mon $pc 2>/dev/null
  rm -f "$a"
  if [ -n "$prev" ]; then pw-metadata 0 "$key" "$prev" Spa:String:JSON; else pw-metadata -d 0 "$key"; fi >/dev/null 2>&1
}}
trap finish EXIT
trap 'exit 1' HUP INT TERM PIPE
pw-link -m -l -o 2>/dev/null &
mon=$!
pw-cat --playback --raw --format s16 --rate {rate} --channels 1 --latency 20ms \
  -P '{{ media.class = "Audio/Source" node.name = "{NODE}" node.description = "Microphone (shared by nex)" node.always-process = true }}' - <"$a" >/dev/null &
pc=$!
pw-metadata 0 "$key" '{{"name":"{NODE}"}}' Spa:String:JSON >/dev/null 2>&1
echo ready
cat >"$a""#,
        rate = audio::RATE
    )
}

/// The ALSA waiting session: see the module comment. Signals end it with the FIFO removed.
///
/// Once the FIFO is open its name is gone, and may soon be the next session's: from then on
/// the exit trap leaves it alone. The pid file lets [`remove_script`] end a session whose ssh
/// was killed while it waited (nothing else would: it's blocked opening the FIFO).
pub(super) fn wait_script() -> String {
    format!(
        r#"f="$HOME/.nex/mic.fifo"
p="$HOME/.nex/mic.wait.$$"
echo $$ > "$p" || exit 1
trap 'rm -f "$f" "$p"' EXIT
trap 'exit 1' HUP INT TERM PIPE
rm -f "$f"
mkfifo -m 600 "$f" || exit 1
exec 3>"$f"
rm -f "$f"
trap 'rm -f "$p"' EXIT
echo ready
dd obs={BLOCK} 2>/dev/null >&3"#
    )
}
