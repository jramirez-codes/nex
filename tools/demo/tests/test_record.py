"""A take that goes wrong stops the script, and never hangs it."""

import subprocess
import sys
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import record  # noqa: E402
import session  # noqa: E402
import trailer  # noqa: E402

FRAME = b"\x10" * (64 * 40 * 4)


class FakeCamera:
    width, height, pix_fmt = 64, 40, "rgb0"

    def __init__(self, fail_at: int | None = None):
        self.shown, self.fail_at = 0, fail_at

    def frame(self, changed: bool = False) -> bytes:
        self.shown += 1
        if self.shown == self.fail_at:
            raise RuntimeError("no more frames")
        time.sleep(0.001)
        return FRAME


def recorder(encoder: str, camera: FakeCamera) -> record.Recorder:
    """A Recorder of `camera`, with the shell command `encoder` in place of ffmpeg."""
    popen = subprocess.Popen
    with mock.patch.object(record.subprocess, "Popen", lambda cmd, **kw: popen(["sh", "-c", encoder], **kw)):
        return record.Recorder(SimpleNamespace(camera=lambda: camera), Path("unused.mkv"))


class Failures(unittest.TestCase):
    def finish(self, rec: record.Recorder) -> BaseException | None:
        """What finish() raises; fails if it hangs."""
        raised: list[BaseException] = []

        def run() -> None:
            try:
                rec.finish()
            except Exception as e:  # noqa: BLE001
                raised.append(e)
        t = threading.Thread(target=run, daemon=True)
        t.start()
        t.join(10)
        self.assertFalse(t.is_alive(), "finish() hangs")
        return raised[0] if raised else None

    def film(self, encoder: str, fail_at: int | None = None) -> BaseException | None:
        rec = recorder(encoder, FakeCamera(fail_at))
        rec.start()
        time.sleep(0.5)
        return self.finish(rec)

    def test_a_good_take_raises_nothing(self):
        self.assertIsNone(self.film("exec cat >/dev/null"))

    def test_an_encoder_that_dies_early_ends_the_take(self):
        self.assertIsInstance(self.film("exit 3"), RuntimeError)
        self.assertIsInstance(self.film("head -c 50000 >/dev/null; exit 1"), RuntimeError)

    def test_a_full_queue_does_not_keep_it_waiting(self):
        # Reads nothing until it dies: by then the queue is full and both threads wait.
        self.assertIsInstance(self.film("sleep 1; exit 1"), RuntimeError)

    def test_an_encoder_that_fails_at_the_end_is_noticed(self):
        self.assertIn("exited with 1", str(self.film("cat >/dev/null; exit 1")))

    def test_a_camera_that_fails_is_noticed(self):
        self.assertIn("no more frames", str(self.film("exec cat >/dev/null", fail_at=20)))

    def test_a_nex_that_quit_stops_the_take(self):
        s = session.Session.__new__(session.Session)
        s.sway = None
        s.nex = subprocess.Popen(["true"])
        s.nex.wait()
        with self.assertRaisesRegex(SystemExit, "nex quit"):
            s.check()

    def test_what_is_missing_is_named_before_filming(self):
        with mock.patch.object(session, "IN_APP", ("bash", "no-such-program")), \
                self.assertRaisesRegex(SystemExit, "no-such-program"):
            session.check()

    def test_a_take_shorter_than_its_list_is_refused(self):
        footage = trailer.Footage.__new__(trailer.Footage)
        footage.name, footage.times, footage.next, footage.frame = "demo", [0.0, 0.1], 0, None
        footage.proc = SimpleNamespace(stdout=SimpleNamespace(read=lambda n: b""))
        with self.assertRaisesRegex(SystemExit, "frame 0 of 2"):
            footage.at(1.0)


if __name__ == "__main__":
    unittest.main()
