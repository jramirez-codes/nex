"""The parts of the trailer that need neither a GPU nor nex: its timeline, the camera's
arithmetic and the virtual keyboard's keys."""

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import make_clips  # noqa: E402
import shots  # noqa: E402
import trailer  # noqa: E402
import wayland  # noqa: E402


class Story(unittest.TestCase):
    def test_every_clip_has_its_shot(self):
        names = {s.__name__ for s in shots.SHOTS}
        self.assertEqual({c.shot for c in trailer.STORY}, names)

    def test_agents_and_notes_open_it_and_get_most_of_it(self):
        self.assertEqual([c.shot for c in trailer.STORY[:2]], ["agents", "notes"])
        self.assertGreater((trailer.STORY[2].start - trailer.INTRO) / (trailer.FINALE - trailer.INTRO), 0.55)
        for at in (trailer.POSTER_AT, trailer.SHARE_AT, trailer.LOOP_AT):
            self.assertTrue(trailer.INTRO + 1 < at < trailer.STORY[1].start, "what shows before it plays is the agents")

    def test_every_caption_stays_long_enough_to_read(self):
        starts = [(at, f"{title} {line}") for c in trailer.STORY for at, title, line in c.captions]
        self.assertEqual([c.captions[0][0] for c in trailer.STORY], [c.start for c in trailer.STORY])
        for (at, text), (until, _) in zip(starts, starts[1:] + [(trailer.FINALE, "")]):
            self.assertEqual(at * 2 % 1, 0, f"{text!r} is off the beat")
            # Lit from 0.35 s in until the next cut; these few words take about 1 s per 24 characters.
            self.assertGreaterEqual(until - at - 0.35, len(text) / 24, text)

    def test_the_music_builds_with_the_cut(self):
        turns = [at for c in trailer.STORY for at, _, _ in c.captions]
        self.assertEqual([t for t in trailer.BUILD if t not in turns], [])
        self.assertEqual(sorted(trailer.TURNS + [c.start for c in trailer.STORY]), turns)

    def test_cuts_are_in_order_and_on_the_beat(self):
        starts = [trailer.INTRO] + [c.start for c in trailer.STORY[1:]] + [trailer.FINALE, trailer.DURATION]
        self.assertEqual(trailer.STORY[0].start, trailer.INTRO)
        for a, b in zip(starts, starts[1:]):
            self.assertGreaterEqual(b - a, 2.0, "a clip too short to read its caption")
        for t in starts:
            self.assertEqual(t * 2 % 1, 0, f"{t} s is off the 120 bpm beat")

    def test_beats_and_camera_run_forward_and_the_camera_stays_sharp(self):
        for clip in trailer.STORY:
            for keys in (clip.beats, clip.camera):
                times = [k[0] for k in keys]
                self.assertEqual(times, sorted(set(times)), clip.shot)
            # Zoomed further than this, the picture would be enlarged beyond what was filmed.
            self.assertLess(max(z for _, z, _, _ in clip.camera), trailer.PER, clip.shot)

    def test_at_most_two_windows_are_on_screen(self):
        for n in range(int(trailer.DURATION * 20)):
            t = n / 20
            self.assertLessEqual(sum(c.start <= t < trailer.end_of(i) for i, c in enumerate(trailer.STORY)), 2, t)


class Time(unittest.TestCase):
    def test_a_moment_of_the_take_lands_on_its_beat(self):
        clip = trailer.Clip("x", 2.0, [], [(2.0, "start", -0.5), (4.0, "end", 0.0)])
        with mock.patch.object(trailer, "take", return_value=({"start": 1.5, "end": 9.0}, [], [])):
            self.assertAlmostEqual(trailer.take_time(clip, 2.0), 1.0)
            self.assertAlmostEqual(trailer.take_time(clip, 3.0), 5.0)
            self.assertAlmostEqual(trailer.take_time(clip, 7.0), 9.0)  # held at the end

    def test_camera_moves_ease_and_hold(self):
        keys = [(1.0, 1.0), (2.0, 2.0)]
        self.assertEqual([trailer.track(keys, t)[0] for t in (0.0, 1.0, 1.5, 2.0, 5.0)], [1.0, 1.0, 1.5, 2.0, 2.0])


class Sample(unittest.TestCase):
    def test_a_box_past_the_edges_is_padded_with_nothing(self):
        img = Image.new("RGBA", (100, 100), (255, 0, 0, 255))
        out = trailer.sample(img, (-100, -100, 100, 100), (200, 200))
        self.assertEqual(out.getpixel((50, 50))[3], 0)
        self.assertEqual(out.getpixel((150, 150)), (255, 0, 0, 255))

    def test_a_box_outside_is_empty(self):
        img = Image.new("RGBA", (10, 10), (255, 0, 0, 255))
        self.assertIsNone(trailer.sample(img, (50, 0, 60, 10), (20, 20)).getchannel("A").getbbox())


class Keys(unittest.TestCase):
    def test_characters_are_on_a_us_keyboard(self):
        self.assertEqual([wayland.CHARS[c] for c in "aA1!;\"~|? "],
                         [(30, 0), (30, 1), (2, 0), (2, 1), (39, 0), (40, 1), (41, 1), (43, 1), (53, 1), (57, 0)])

    def test_every_key_the_shots_press_is_known(self):
        self.assertEqual([wayland.keycode(k) for k in ("T", "Return", "Left")], [20, 28, 105])
        with self.assertRaises(KeyError):
            wayland.keycode("Hyper")


class Clips(unittest.TestCase):
    def test_marks_become_spans(self):
        marks = [{"clip": "a", "event": "start", "t": 1.0}, {"clip": "a", "event": "end", "t": 3.0},
                 {"clip": "b", "event": "start", "t": 4.0}]  # b never ended: a failed scene
        self.assertEqual(make_clips.clips(marks), {"a": (1.0, 3.0)})


class Takes(unittest.TestCase):
    def test_a_take_is_read_back_and_its_frames_found_by_time(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(trailer, "TAKES", Path(tmp)):
            (Path(tmp) / "demo.json").write_text(json.dumps(
                {"marks": [{"clip": "demo", "event": "start", "t": 0.5}], "pointer": [], "times": [0.0, 0.1, 2.0]}))
            self.assertEqual(trailer.take("demo")[0], {"start": 0.5})
            footage = trailer.Footage.__new__(trailer.Footage)
            footage.times = trailer.take("demo")[2]
            self.assertEqual([footage._index(t) for t in (-1, 0.05, 0.1, 1.9, 2.0, 9)], [0, 0, 1, 1, 2, 2])


if __name__ == "__main__":
    unittest.main()
