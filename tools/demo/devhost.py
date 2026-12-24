"""The demo "server" record.py and appstore.py connect to: a private sshd on this machine with
a throwaway home, so your own ~/.ssh, ~/.nex and sshd are never touched.

The sshd runs as you, on a spare loopback port, from a folder of its own (host key, config,
authorized_keys), and lets in only the keys this module writes. Whoever logs in with one of
them gets the throwaway `home` as HOME: the demo todo repo (with the stub pipeline, see
agents/, and an uncommitted change for the Changes pane), a shell with a tidy prompt that
starts in it, and the nex-host nex installs there. Nothing it starts lives outside `base`.

Two ways in:
  Server.start(config_dir)   as a `nex --remote` device that connected before (appstore.py):
                             its key, remote.json and known_hosts in nex's config folder
  Server.ssh_config(dir)     as `ssh devbox` (record.py): a key, known_hosts and an ssh_config
                             to pass with `ssh -F`
"""

import json
import os
import shutil
import socket
import subprocess
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ALIAS = "devbox"  # what `ssh` (and so nex's pane headers) call the server


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def run(*cmd, **kw) -> subprocess.CompletedProcess:
    return subprocess.run([str(c) for c in cmd], check=True, capture_output=True, text=True, **kw)


class Server:
    """sshd on a spare port of this machine (loopback only), run as you, letting in only the keys
    written here. Whoever logs in with one gets `home` as HOME, so the shells, the repo and
    nex-host all live under `base`."""

    def __init__(self, base: Path):
        self.base, self.home, self.port = base, base / "home", free_port()
        self.sshd_dir = base / "sshd"
        self.repo = self.home / "todo"
        self.user = os.environ.get("USER") or run("id", "-un").stdout.strip()
        # What pane headers call the host. Any name under .localhost is this machine where
        # the resolver follows RFC 6761 (systemd-resolved does); else the address has to do.
        self.host = "127.0.0.1"
        try:
            if all(a[4][0] in ("127.0.0.1", "::1") for a in socket.getaddrinfo("devbox.localhost", self.port)):
                self.host = "devbox.localhost"
        except OSError:
            pass
        self.sshd: subprocess.Popen | None = None

    def start(self, config_dir: Path | None = None) -> None:
        """Start sshd and make the home. With `config_dir`, also let in nex's device key there,
        as `nex --remote` uses it (see appstore.py)."""
        self.sshd_dir.mkdir(parents=True)
        self.home.mkdir()
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.sshd_dir / "host_key")
        (self.sshd_dir / "authorized_keys").write_text("")
        (self.sshd_dir / "sshd_config").write_text(
            f"Port {self.port}\nListenAddress 127.0.0.1\nListenAddress ::1\nHostKey {self.sshd_dir}/host_key\n"
            f"PidFile {self.sshd_dir}/sshd.pid\nAuthorizedKeysFile {self.sshd_dir}/authorized_keys\n"
            "PasswordAuthentication no\nKbdInteractiveAuthentication no\nUsePAM no\n"
            "StrictModes no\nPermitUserEnvironment yes\nPrintMotd no\nPrintLastLog no\n")
        if config_dir is not None:
            self._nex_device(config_dir)

        self.sshd = subprocess.Popen(["/usr/sbin/sshd", "-D", "-e", "-f", str(self.sshd_dir / "sshd_config")],
                                     stderr=subprocess.DEVNULL)
        for _ in range(100):
            try:
                socket.create_connection((self.host, self.port), timeout=0.2).close()
                break
            except OSError:
                time.sleep(0.05)
        else:
            raise SystemExit("the private sshd didn't start (is /usr/sbin/sshd installed?)")
        self._make_home()

    def _authorize(self, public_key: str) -> None:
        """Let `public_key` in, logging in to the throwaway home."""
        with (self.sshd_dir / "authorized_keys").open("a") as f:
            f.write(f'environment="HOME={self.home}",environment="SHELL=/bin/bash",'
                    f'environment="PATH={self.home}/.demo-bin:/usr/local/bin:/usr/bin:/bin" {public_key.strip()}\n')

    def _host_key(self) -> str:
        return " ".join((self.sshd_dir / "host_key.pub").read_text().split()[:2])

    def _nex_device(self, config_dir: Path) -> None:
        """nex's side, as if this device had connected before: its key (let in here), the host
        it belongs to, and the host's own key as one nex has trusted."""
        config_dir.mkdir(parents=True, exist_ok=True)
        comment = "nex-device-appstore"
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", comment, "-f", config_dir / "device_key")
        self._authorize((config_dir / "device_key.pub").read_text())
        (config_dir / "remote.json").write_text(json.dumps({
            "server": {"host": self.host, "port": self.port, "user": self.user},
            "comment": comment, "key_expires": int(time.time()) + 30 * 86_400}))
        (config_dir / "known_hosts").write_text(f"[{self.host}]:{self.port} {self._host_key()}\n")

    def ssh_config(self, dir: Path) -> Path:
        """A client key (let in here), a known_hosts trusting this sshd, and an ssh_config whose
        host `devbox` is this server, all in `dir`. Returns the ssh_config's path: `ssh -F` it.
        Call after start()."""
        dir.mkdir(parents=True, exist_ok=True)
        key = dir / "ssh_key"
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "nex-demo", "-f", key)
        self._authorize((dir / "ssh_key.pub").read_text())
        (dir / "ssh_known_hosts").write_text(f"{ALIAS} {self._host_key()}\n")
        config = dir / "ssh_config"
        config.write_text(
            f"Host {ALIAS}\n"
            f"  HostName 127.0.0.1\n  Port {self.port}\n  User {self.user}\n"
            f"  IdentityFile {key}\n  IdentitiesOnly yes\n"
            f"  HostKeyAlias {ALIAS}\n  UserKnownHostsFile {dir / 'ssh_known_hosts'}\n"
            "  StrictHostKeyChecking yes\n  BatchMode yes\n")
        return config

    def _make_home(self) -> None:
        """The demo repo with something for Changes to show, and a shell with a tidy prompt
        that starts in it."""
        run(REPO / "tools/demo/agents/setup.sh", self.repo)
        git = ["git", "-c", "user.name=demo", "-c", "user.email=demo@example.com", "commit", "-q", "--allow-empty", "-m"]
        for subject in ("Keep todos in todos.json", "done: mark a todo by its id", "ls: show what's left first",
                        "Tests for add, done and ls"):
            run(*git, subject, cwd=self.repo)
        for todo in ("review the stats PR", "write the export docs", "ship 0.2.0"):
            run("python3", "-m", "app.cli", "add", todo, cwd=self.repo)
        cli = self.repo / "app" / "cli.py"
        if cli.exists():
            cli.write_text(cli.read_text().rstrip("\n") + '\n\n\ndef version() -> str:\n'
                           '    """The version `--version` prints."""\n    return "0.2.0"\n')
        (self.repo / "NOTES.md").write_text("# Notes\n\n- stats, search and export: one PR each\n"
                                            "- keep each command in its own file\n")
        (self.home / ".gitconfig").write_text("[user]\n\tname = demo\n\temail = demo@example.com\n")
        (self.home / ".bashrc").write_text(
            f'cd "{self.repo}" 2>/dev/null\n'
            'export LANG=C.UTF-8 HISTFILE=/dev/null PATH="$HOME/.nex/bin:$PATH"\n'
            # Say where it is (OSC 7), so tabs and splits opened from it start in the same
            # folder. As a host other than this machine's name: nex takes a report naming this
            # machine for a local shell's, and this "server" is this machine.
            r'''PROMPT_COMMAND='printf "\e]7;file://devbox%s\a" "$PWD"; echo >> "$HOME/.demo-prompts"' ''' "\n"
            # The line in .demo-prompts says that a shell is ready (Driver.prompts).
            # The window title is the tab's name: a server's, not this machine's.
            r"PS1='\[\e]0;dev@devbox: ~/todo\a\]\[\e[1;35m\]todo\[\e[0m\] \[\e[2m\]on\[\e[0m\] "
            r"\[\e[36m\] $(git branch --show-current)\[\e[0m\] \[\e[1;32m\]❯\[\e[0m\] '" "\n")
        (self.home / ".bash_profile").write_text(". ~/.bashrc\n")
        # The files are yours, and nex's Properties names their owner: say "dev" instead.
        stat = self.home / ".demo-bin" / "stat"
        stat.parent.mkdir()
        stat.write_text('#!/bin/sh\nout=$(/usr/bin/stat "$@") || exit\n'
                        f'printf \'%s\\n\' "$out" | sed \'s/\\b{self.user}\\b/dev/g\'\n')
        stat.chmod(0o755)

    def _kill_home(self) -> None:
        # nex-host's daemon and the agents it runs: everything started from the throwaway home.
        subprocess.run(["pkill", "-KILL", "-f", str(self.home)], capture_output=True)

    def reset(self) -> None:
        """A fresh home: whatever ran from the old one stopped (nex-host, its agents and
        worktrees), the demo repo made again. The keys and sshd stay, and so does the nex-host
        nex installed: nex only reinstalls it after its host watch retries (3 s or more), and a
        scene types `nex-host pipe` sooner than that."""
        self._kill_home()
        time.sleep(0.3)
        nex_host = self.home / ".nex" / "bin" / "nex-host"
        kept = self.base / "nex-host.kept"
        if nex_host.exists():
            shutil.copy2(nex_host, kept)
        subprocess.run(["rm", "-rf", str(self.home)], check=True)
        self.home.mkdir()
        self._make_home()
        if kept.exists():
            nex_host.parent.mkdir(parents=True)
            shutil.move(kept, nex_host)

    def stop(self) -> None:
        self._kill_home()
        if self.sshd:
            subprocess.run(["pkill", "-KILL", "-P", str(self.sshd.pid)], capture_output=True)
            self.sshd.kill()
            self.sshd.wait()
