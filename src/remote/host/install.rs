//! Installing `nex-host` on a host: the check and install scripts, the binary to send
//! (bundled or local), and gzip.

use std::io::Write;
use std::path::PathBuf;

use nex_host::proto;

#[cfg(all(test, target_os = "linux"))]
use crate::remote::SshTarget;
use crate::remote::host::HostError;
#[cfg(all(test, target_os = "linux"))]
use crate::remote::host::run;
#[cfg(all(test, target_os = "linux"))]
use crate::remote::transport::Transport;
use crate::remote::{RemoteError, posix_quote};

/// The Rust target a host needs, from its `uname -sm`.
pub fn target_triple(uname: &str) -> Option<&'static str> {
    let mut words = uname.split_whitespace();
    let (os, arch) = (words.next()?, words.next()?);
    Some(match (os, arch) {
        ("Linux", "x86_64" | "amd64") => "x86_64-unknown-linux-musl",
        ("Linux", "aarch64" | "arm64") => "aarch64-unknown-linux-musl",
        ("Darwin", "arm64" | "aarch64") => "aarch64-apple-darwin",
        ("Darwin", "x86_64") => "x86_64-apple-darwin",
        _ => return None,
    })
}

/// The `nex-host` build for `triple`, from wherever nex finds one:
/// - `$NEX_HOST_DIR/nex-host-<triple>`
/// - next to nex: `../share/nex/host/` (the tarball and .deb), `../Resources/host/` (the
///   macOS app), `host/`
/// - in a development build, cargo's own `target/<triple>/{release,debug}/nex-host`.
pub fn local_binary(triple: &str) -> Option<PathBuf> {
    let name = format!("nex-host-{triple}");
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::var_os("NEX_HOST_DIR") {
        candidates.push(PathBuf::from(dir).join(&name));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(PathBuf::from)) {
        candidates.push(dir.join("../share/nex/host").join(&name));
        candidates.push(dir.join("../Resources/host").join(&name));
        candidates.push(dir.join("host").join(&name));
    }
    if cfg!(debug_assertions) {
        let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join(triple);
        candidates.push(target.join("release/nex-host"));
        candidates.push(target.join("debug/nex-host"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// What the install check prints: `uname Linux x86_64`, `gzip yes` if the host can unpack a
/// gzipped binary, then if it's installed, `version nex-host 0.11.0 (protocol 1)` and
/// `shim on` (or `off`).
pub(super) const CHECK_SCRIPT: &str = r#"echo "uname $(uname -sm)"; command -v gzip >/dev/null 2>&1 && echo "gzip yes"; p="$HOME/.nex/bin/nex-host"; if [ -x "$p" ]; then echo "version $("$p" --version 2>/dev/null)"; echo "shim $("$p" shim status 2>/dev/null)"; fi; true"#;

/// How the watch's script ends when the host needs this nex's nex-host first.
pub(super) const NEEDS_INSTALL: i32 = 86;

/// Start the watch if the host has this nex's nex-host (one that answers `shim status`),
/// saying first whether the shim is on. If not, print the install check and exit with
/// [`NEEDS_INSTALL`].
pub(super) fn watch_script() -> String {
    let want = posix_quote(&proto::version_line());
    format!(
        r#"p="$HOME/.nex/bin/nex-host"; if [ -x "$p" ] && [ "$("$p" --version 2>/dev/null)" = {want} ] && s=$("$p" shim status 2>/dev/null) && [ -n "$s" ]; then echo "shim $s"; exec "$p" watch; fi; {CHECK_SCRIPT}; exit {NEEDS_INSTALL}"#
    )
}

/// Put the binary arriving on stdin (gzipped, with `gzip`) in place: a temporary file, then
/// a rename, so a daemon still running the old one keeps going and nothing half-written is
/// ever run.
pub(super) fn install_script(gzip: bool) -> String {
    let unpack = if gzip { "gzip -dc" } else { "cat" };
    INSTALL_SCRIPT.replace("cat >", &format!("{unpack} >"))
}

pub(super) const INSTALL_SCRIPT: &str = r#"d="$HOME/.nex/bin" && mkdir -p "$d" && chmod 700 "$HOME/.nex" && cat > "$d/nex-host.tmp" && chmod 700 "$d/nex-host.tmp" && mv -f "$d/nex-host.tmp" "$d/nex-host" && echo "version $("$d/nex-host" --version)" && echo "shim $("$d/nex-host" shim status)""#;

/// What the install check found on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostInfo {
    pub uname: String,
    /// The installed `nex-host --version`, if it's installed.
    pub version: Option<String>,
    /// Its shim is in the shell's config (see `nex-host/src/agent_setup/shim.rs`). `None` from a
    /// nex-host too old to say.
    pub shim: Option<bool>,
    /// The host has `gzip`, so the binary can travel compressed.
    pub gzip: bool,
}

impl HostInfo {
    pub(super) fn parse(out: &str) -> HostInfo {
        let mut info = HostInfo::default();
        for line in out.lines() {
            match line.trim().split_once(' ') {
                Some(("uname", v)) => info.uname = v.trim().to_string(),
                Some(("version", v)) if !v.trim().is_empty() => info.version = Some(v.trim().to_string()),
                Some(("shim", v)) => info.shim = matches!(v.trim(), "on" | "off").then(|| v.trim() == "on"),
                Some(("gzip", v)) => info.gzip = v.trim() == "yes",
                _ => {}
            }
        }
        info
    }

    /// It's this nex's nex-host. (One built before `shim` had the same version line: it
    /// doesn't answer `shim status`, so it's replaced too.)
    pub(super) fn current(&self) -> bool {
        self.version.as_deref() == Some(proto::version_line().as_str()) && self.shim.is_some()
    }
}

/// Make sure the host has this nex's `nex-host`, installing it if not. Blocks. The watch does
/// the same, folded into starting up (see [`watch_script`]). Only the install test uses it.
#[cfg(all(test, target_os = "linux"))]
pub fn ensure(target: &SshTarget) -> Result<HostInfo, HostError> {
    let transport = Transport::Ssh(target.clone());
    ensure_with(|script, stdin| run(&transport, script, stdin))
}

/// [`ensure`] over any connection: `run` runs a script on the host (feeding it the bytes
/// given) and returns what it printed. Checks for `nex-host connect` too, which nex's own ssh
/// client (Android, `--remote`) needs: a build from before `connect` can carry the same version
/// line, so it's asked for by name, and replaced when it's missing.
pub fn ensure_with(mut run: impl FnMut(&str, Option<&[u8]>) -> Result<String, HostError>) -> Result<HostInfo, HostError> {
    let out = run(&format!("{CHECK_SCRIPT}; {CONNECT_CHECK}"), None)?;
    let info = HostInfo::parse(&out);
    if info.current() && out.lines().any(|l| l == "connect yes") {
        return Ok(info);
    }
    install(run, info)
}

/// Prints `connect yes` when the installed nex-host has `connect`.
pub(super) const CONNECT_CHECK: &str = r#""$HOME/.nex/bin/nex-host" help 2>/dev/null | grep -q "nex-host connect" && echo "connect yes"; true"#;

/// The `nex-host` program for `triple`: built into the app where there is no folder of
/// builds beside it (the phone apps: `platform::bundled_nex_host`), else from [`local_binary`].
fn binary(triple: &str) -> Result<Vec<u8>, String> {
    if let Some(bytes) = crate::platform::bundled_nex_host(triple) {
        return Ok(bytes.to_vec());
    }
    let path = local_binary(triple).ok_or_else(|| format!("nex has no {triple} build"))?;
    std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Send this nex's `nex-host` to a host the install check said `info` about. Blocks.
pub(super) fn install(mut run: impl FnMut(&str, Option<&[u8]>) -> Result<String, HostError>, info: HostInfo) -> Result<HostInfo, HostError> {
    let HostInfo { uname, gzip, .. } = info;
    let triple = target_triple(&uname).ok_or_else(|| HostError::Unsupported(uname.clone()))?;
    let mut bytes = binary(triple).map_err(|e| HostError::Unsupported(format!("{uname} ({e})")))?;
    if gzip {
        bytes = gzipped(&bytes).map_err(|e| RemoteError::Other(format!("compressing nex-host: {e}")))?;
    }
    let installed = HostInfo { uname, gzip, ..HostInfo::parse(&run(&install_script(gzip), Some(&bytes))?) };
    if installed.current() {
        Ok(installed)
    } else {
        Err(RemoteError::Other(format!("installed nex-host says {:?}", installed.version.unwrap_or_default())).into())
    }
}

/// `bytes` as a gzip stream, as small as it gets (once per install, about 50 ms for nex-host).
pub(super) fn gzipped(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut gz = flate2::write::GzEncoder::new(Vec::with_capacity(bytes.len() / 2), flate2::Compression::best());
    gz.write_all(bytes)?;
    gz.finish()
}
