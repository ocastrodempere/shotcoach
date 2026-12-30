import unittest

import numpy as np

from scorebug import TEMPLATES, changes, scores


class ScorebugTests(unittest.TestCase):
    def test_glyphs_and_missing_overlay(self):
        crops = np.zeros((11, 116, 320), dtype=np.uint8)
        for i in range(10):
            for x, digit in [(51, 2), (74, i), (257, i)]:
                crops[i, 18:42, x:x+22] = TEMPLATES[digit].repeat(3, 0).repeat(2, 1) * 255
        home, away = scores(crops)
        self.assertEqual(home.tolist(), list(range(20, 30)) + [-1])
        self.assertEqual(away.tolist(), list(range(10)) + [-1])

    def test_stable_readings_only(self):
        values = [-1, 0, 0, 0, 7, 2, 2, 2, -1, 2, 3, 3, 3, 5]
        self.assertEqual(list(changes(values)), [(2.5, 2, 2), (5, 1, 3)])

