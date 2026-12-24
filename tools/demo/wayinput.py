"""A virtual keyboard and mouse for a headless Wayland compositor (sway), in plain Python.

It speaks just enough of the Wayland wire protocol to use the two wlroots-style protocols
wtype and wlrctl use (zwp_virtual_keyboard_v1, zwlr_virtual_pointer_v1). Unlike a wtype
process per key, one keyboard with a real US keymap stays plugged in for the whole take: the
window keeps its focus (nex pauses some animations without it), no first key is lost, and
every character is on the key nex expects.
"""

import os
import socket
import struct
import time

SHIFT, CTRL, ALT = 1, 4, 8                       # xkb modifier masks
MODS = {"SHIFT": (SHIFT, 42), "CTRL": (CTRL, 29), "ALT": (ALT, 56)}

# evdev key codes (linux/input-event-codes.h) of a US keyboard.
_ROWS = ((2, "1234567890-=", "!@#$%^&*()_+"), (16, "qwertyuiop[]", "QWERTYUIOP{}"),
         (30, "asdfghjkl;'`", 'ASDFGHJKL:"~'), (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"))
CHARS = {" ": (57, 0), "\n": (28, 0)}
for _base, _plain, _shifted in _ROWS:
    for _i, (_p, _s) in enumerate(zip(_plain, _shifted)):
        CHARS[_p], CHARS[_s] = (_base + _i, 0), (_base + _i, SHIFT)
KEYS = {"Escape": 1, "BackSpace": 14, "Tab": 15, "Return": 28, "space": 57, "Home": 102, "Up": 103,
        "Page_Up": 104, "Left": 105, "Right": 106, "End": 107, "Down": 108, "Page_Down": 109,
        "Delete": 111, "minus": 12, "equal": 13}

KEYMAP = b"""xkb_keymap {
xkb_keycodes { include "evdev+aliases(qwerty)" };
xkb_types { include "complete" };
xkb_compat { include "complete" };
xkb_symbols { include "pc+us+inet(evdev)" };
};\0"""
BTN_LEFT = 272


def keycode(key: str) -> int:
    """The evdev code of `key`: a name in KEYS, or a character (whatever its case)."""
    return KEYS[key] if key in KEYS else CHARS[key.lower()][0]


def _string(s: str) -> bytes:
    raw = s.encode() + b"\0"
    return struct.pack("=I", len(raw)) + raw + b"\0" * (-len(raw) % 4)


class Input:
    """The devices, plugged in at the compositor listening on `display` (a socket's path)."""

    def __init__(self, display: str, width: int, height: int):
        self.size = (width, height)
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(5)
        self.sock.connect(display)
        self.t0 = time.monotonic()
        self.next_id = 2
        self.buf = b""
        registry = self._new()
        self._send(1, 1, struct.pack("=I", registry))              # wl_display.get_registry
        found = self._globals(registry)
        ids = {}
        for name in ("wl_seat", "zwp_virtual_keyboard_manager_v1", "zwlr_virtual_pointer_manager_v1"):
            if name not in found:
                raise SystemExit(f"the compositor has no {name}: use sway")
            ids[name] = self._new()
            self._send(registry, 0, struct.pack("=I", found[name]) + _string(name)
                       + struct.pack("=II", 1, ids[name]))         # wl_registry.bind
        self.kb, self.ptr = self._new(), self._new()
        self._send(ids["zwp_virtual_keyboard_manager_v1"], 0, struct.pack("=II", ids["wl_seat"], self.kb))
        self._send(ids["zwlr_virtual_pointer_manager_v1"], 0, struct.pack("=II", ids["wl_seat"], self.ptr))
        fd = os.memfd_create("keymap")
        os.write(fd, KEYMAP)
        self._send(self.kb, 0, struct.pack("=II", 1, len(KEYMAP)), fd)  # .keymap, xkb_v1
        os.close(fd)
        self._sync()

    def _new(self) -> int:
        self.next_id += 1
        return self.next_id - 1

    def _send(self, obj: int, opcode: int, args: bytes = b"", fd: int | None = None) -> None:
        msg = struct.pack("=II", obj, (len(args) + 8) << 16 | opcode) + args
        if fd is None:
            self.sock.sendall(msg)
        else:
            socket.send_fds(self.sock, [msg], [fd])

    def _events(self):
        """Every event up to the answer to a wl_display.sync sent now."""
        done = self._new()
        self._send(1, 0, struct.pack("=I", done))
        while True:
            while len(self.buf) < 8 or len(self.buf) < struct.unpack_from("=I", self.buf, 4)[0] >> 16:
                data = self.sock.recv(65536)
                if not data:
                    raise SystemExit("the compositor closed the connection")
                self.buf += data
            obj, word = struct.unpack_from("=II", self.buf)
            body, self.buf = self.buf[8:word >> 16], self.buf[word >> 16:]
            if obj == done:
                return
            if obj == 1 and word & 0xFFFF == 0:                    # wl_display.error
                raise SystemExit(f"wayland error: {body[12:].decode(errors='replace')}")
            yield obj, word & 0xFFFF, body

    def _sync(self) -> None:
        for _ in self._events():
            pass

    def _globals(self, registry: int) -> dict[str, int]:
        found = {}
        for obj, opcode, body in self._events():
            if obj == registry and opcode == 0:
                name, n = struct.unpack_from("=II", body)
                found[body[8:8 + n - 1].decode()] = name
        return found

    def _ms(self) -> int:
        return int((time.monotonic() - self.t0) * 1000)

    def _key(self, code: int, down: bool) -> None:
        self._send(self.kb, 1, struct.pack("=III", self._ms(), code, down))

    def _mods(self, mask: int) -> None:
        self._send(self.kb, 2, struct.pack("=IIII", mask, 0, 0, 0))

    def press(self, code: int, mask: int = 0) -> None:
        """Press and let go of key `code` with the modifiers in `mask` held."""
        held = [(m, c) for m, c in MODS.values() if mask & m]
        for _, c in held:
            self._key(c, True)
        self._mods(mask)
        self._key(code, True)
        time.sleep(0.012)
        self._key(code, False)
        for _, c in held:
            self._key(c, False)
        self._mods(0)
        self._sync()

    def key(self, key: str, mods: str = "") -> None:
        """Press `key` with `mods`, e.g. ("T", "CTRL_SHIFT")."""
        mask = 0
        for m in mods.split("_"):
            if m:
                mask |= MODS[m][0]
        self.press(keycode(key), mask)

    def type(self, text: str, delay: float = 0.045) -> None:
        for ch in text:
            code, mask = CHARS[ch]
            self.press(code, mask)
            time.sleep(delay)

    def move(self, x: float, y: float) -> None:
        """The pointer to (x, y), in the output's logical pixels."""
        w, h = self.size
        self._send(self.ptr, 1, struct.pack("=IIIII", self._ms(), round(x * 16), round(y * 16), w * 16, h * 16))
        self._send(self.ptr, 4)
        self._sync()

    def button(self, down: bool) -> None:
        self._send(self.ptr, 2, struct.pack("=III", self._ms(), BTN_LEFT, down))
        self._send(self.ptr, 4)
        self._sync()

    def close(self) -> None:
        self.sock.close()
