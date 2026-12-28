import math
import subprocess
import sys
import tempfile
import unittest
import wave
from array import array
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import music  # noqa: E402

FULL = 32767


class RenderTest(unittest.TestCase):
    ARGS = (6, [1, 2, 3, 4], 4.5, [2.5], (2, 3, 4))

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.path = Path(cls.tmp.name) / "piece.wav"
        music.render(cls.path, *cls.ARGS)
        with wave.open(str(cls.path), "rb") as f:
            cls.params = f.getparams()
            cls.pcm = array("h", f.readframes(f.getnframes()))
        if sys.byteorder == "big":
            cls.pcm.byteswap()

    def test_format(self):
        self.assertEqual(self.params.nframes, 6 * 48_000)
        self.assertEqual(self.params.nchannels, 2)
        self.assertEqual(self.params.sampwidth, 2)
        self.assertEqual(self.params.framerate, 48_000)

    def test_deterministic(self):
        again = Path(self.tmp.name) / "again.wav"
        music.render(again, *self.ARGS)
        self.assertEqual(again.read_bytes(), self.path.read_bytes())

    def test_peak_and_silent_end(self):
        peak = 20 * math.log10(max(map(abs, self.pcm)) / FULL)
        self.assertGreater(peak, -2.5)
        self.assertLess(peak, -1.0)
        tail = self.pcm[-2 * 480:]
        self.assertLess(max(map(abs, tail)), 0.01 * FULL)

    def test_no_gaps_in_the_middle(self):
        window = 2 * 24_000
        for start in range(window, 10 * window, window):
            part = self.pcm[start:start + window]
            rms = math.sqrt(sum(v * v for v in part) / len(part))
            self.assertGreater(rms, 0.005 * FULL, f"window at {start / 96_000} s")

    def test_the_preview_is_as_long_as_the_trailer(self):
        out = Path(self.tmp.name) / "preview.wav"
        subprocess.run([sys.executable, music.__file__, str(out)], check=True)
        with wave.open(str(out), "rb") as f:
            self.assertEqual(f.getnframes(), 30 * 48_000)

    def test_edge_arguments(self):
        for name, cuts, finale in (("no-cuts", [], 1.5), ("late-finale", [0.5, 1.0], 2.0)):
            out = Path(self.tmp.name) / f"{name}.wav"
            music.render(out, 2, cuts, finale, [], (0.5, 1.0, 1.5))
            with wave.open(str(out), "rb") as f:
                self.assertEqual(f.getnframes(), 2 * 48_000)


if __name__ == "__main__":
    unittest.main()
