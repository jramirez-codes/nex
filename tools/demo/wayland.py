"""A virtual keyboard and mouse for, and a camera on, a headless Wayland compositor (sway), in
plain Python: just enough of the Wayland wire protocol for three wlroots ones.

`Input` (zwp_virtual_keyboard_v1, zwlr_virtual_pointer_v1): unlike a wtype process per key, one
keyboard with a real US keymap stays plugged in for the whole take. The window keeps its focus
(nex pauses some animations without it), no first key is lost, and every character is on the
key nex expects.

`Camera` (zwlr_screencopy_v1): each new frame the output shows, straight into shared memory. A
grim process per frame manages about half of a 2400x1500 window's 60 frames a second.
"""

import mmap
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


class Connection:
    """A client of the compositor listening on `display` (a socket's path), with `names` bound,
    each at its version."""

    def __init__(self, display: str, names: dict[str, int]):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(5)
        self.sock.connect(display)
        self.next_id = 2
        self.buf = b""
        registry = self._new()
        self._send(1, 1, struct.pack("=I", registry))              # wl_display.get_registry
        found = self._globals(registry)
        self.ids = {}
        for name, version in names.items():
            if name not in found:
                raise SystemExit(f"the compositor has no {name}: use sway")
            self.ids[name] = self._new()
            self._send(registry, 0, struct.pack("=I", found[name]) + _string(name)
                       + struct.pack("=II", version, self.ids[name]))  # wl_registry.bind

    def _new(self) -> int:
        self.next_id += 1
        return self.next_id - 1

    def _send(self, obj: int, opcode: int, args: bytes = b"", fd: int | None = None) -> None:
        msg = struct.pack("=II", obj, (len(args) + 8) << 16 | opcode) + args
        if fd is None:
            self.sock.sendall(msg)
        else:
            socket.send_fds(self.sock, [msg], [fd])

    def _read(self):
        """Every event as it comes: (object, opcode, arguments)."""
        while True:
            while len(self.buf) < 8 or len(self.buf) < struct.unpack_from("=I", self.buf, 4)[0] >> 16:
                data = self.sock.recv(65536)
                if not data:
                    raise SystemExit("the compositor closed the connection")
                self.buf += data
            obj, word = struct.unpack_from("=II", self.buf)
            body, self.buf = self.buf[8:word >> 16], self.buf[word >> 16:]
            if obj == 1 and word & 0xFFFF == 0:                    # wl_display.error
                raise SystemExit(f"wayland error: {body[12:].decode(errors='replace')}")
            yield obj, word & 0xFFFF, body

    def _events(self):
        """Every event up to the answer to a wl_display.sync sent now."""
        done = self._new()
        self._send(1, 0, struct.pack("=I", done))
        for event in self._read():
            if event[0] == done:
                return
            yield event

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

    def close(self) -> None:
        self.sock.close()


class Input(Connection):
    """The keyboard and mouse, plugged in for as long as this lives."""

    def __init__(self, display: str, width: int, height: int):
        super().__init__(display, {"wl_seat": 1, "zwp_virtual_keyboard_manager_v1": 1,
                                   "zwlr_virtual_pointer_manager_v1": 1})
        self.size = (width, height)
        self.t0 = time.monotonic()
        self.kb, self.ptr = self._new(), self._new()
        seat = self.ids["wl_seat"]
        self._send(self.ids["zwp_virtual_keyboard_manager_v1"], 0, struct.pack("=II", seat, self.kb))
        self._send(self.ids["zwlr_virtual_pointer_manager_v1"], 0, struct.pack("=II", seat, self.ptr))
        fd = os.memfd_create("keymap")
        os.write(fd, KEYMAP)
        self._send(self.kb, 0, struct.pack("=II", 1, len(KEYMAP)), fd)  # .keymap, xkb_v1
        os.close(fd)
        self._sync()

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


class Camera(Connection):
    """Frames of the compositor's only output, without the pointer."""

    PIX_FMT = {1: "bgr0", 0x34324258: "rgb0"}    # wl_shm's XRGB8888 and XBGR8888, as ffmpeg calls them

    def __init__(self, display: str):
        super().__init__(display, {"wl_shm": 1, "wl_output": 1, "zwlr_screencopy_manager_v1": 2})
        self.memory: mmap.mmap | None = None
        self.buffer = 0
        self.frame()                             # sets width, height and pix_fmt
        self.sock.settimeout(None)               # frame(changed=True) waits as long as it takes

    def frame(self, changed: bool = False) -> bytes:
        """The output now, or, with `changed`, as soon as it differs from the last frame."""
        shot = self._new()
        self._send(self.ids["zwlr_screencopy_manager_v1"], 0, struct.pack("=IiI", shot, 0, self.ids["wl_output"]))
        for obj, opcode, body in self._read():
            if obj != shot:
                continue
            if opcode == 0:                      # .buffer: what to copy into
                if self.memory is None:
                    self._allocate(*struct.unpack("=IIII", body))
                self._send(shot, 2 if changed else 0, struct.pack("=I", self.buffer))
            elif opcode == 2:                    # .ready
                break
            elif opcode == 3:
                raise RuntimeError("the compositor couldn't copy a frame")
        self._send(shot, 1)                      # .destroy
        return self.memory[:]

    def _allocate(self, fmt: int, width: int, height: int, stride: int) -> None:
        if fmt not in self.PIX_FMT or stride != width * 4:
            raise SystemExit(f"unexpected screen format {fmt:#x}, {stride} bytes for {width} pixels")
        self.width, self.height, self.pix_fmt = width, height, self.PIX_FMT[fmt]
        fd = os.memfd_create("frame")
        os.ftruncate(fd, stride * height)
        self.memory = mmap.mmap(fd, stride * height)
        pool, self.buffer = self._new(), self._new()
        self._send(self.ids["wl_shm"], 0, struct.pack("=Ii", pool, stride * height), fd)
        self._send(pool, 0, struct.pack("=IiiiiI", self.buffer, 0, width, height, stride, fmt))
        os.close(fd)
