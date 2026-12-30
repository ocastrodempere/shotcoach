import unittest

import numpy as np

from boards import verify


class BoardTests(unittest.TestCase):
    def test_contact_requires_visible_board_at_the_ball_time(self):
        frames = np.zeros((8, 48, 160), dtype=np.uint8)
        pattern = np.zeros((17, 29), dtype=np.uint8)
        pattern[2:15, 5:8] = 255
        pattern[9:14, 2:16] = 150
        frames[5, 10:27, 30:59] = pattern
        templates = [(pattern, 22, 15, 1, 0)]
        points = np.array([[1.36, 416, 200], [1.8, 320, 260]])
        arc = {'apex': 1.0, 'x': 600, 'y': 85}
        matched = verify([arc], points, frames, templates)
        self.assertEqual(len(matched), 1)
        self.assertEqual(matched[0]['distance'], 0)
        self.assertEqual(matched[0]['height'], 115)
        self.assertEqual(verify([arc], points[1:], frames, templates), [])

    def test_descent_follows_the_moving_board_after_contact(self):
        pattern = np.zeros((17, 29), dtype=np.uint8)
        pattern[2:15, 5:8] = 255
        frames = np.zeros((10, 48, 160), dtype=np.uint8)
        frames[5, 10:27, 30:59] = pattern
        frames[6, 10:27, 40:69] = pattern
        templates = [(pattern, 22, 15, 1, 0)]
        arc = {'apex': 1.0, 'x': 600, 'y': 85}
        for x, y, through in [(496, 252, True), (416, 252, False), (496, 175, False)]:
            points = np.array([[1.36, 416, 200], [1.62, x, y]])
            shot, = verify([arc], points, frames, templates)
            self.assertEqual(shot['through'], through)
            self.assertEqual(shot['contact'], 1.36)



