import unittest

import numpy as np

from flights import combine, flights


class FlightTests(unittest.TestCase):
    def test_flight_is_counted_once_and_static_object_rejected(self):
        times = np.arange(-5, 6) * 0.12
        points = np.column_stack([times + 10, 600 + 240*times, 85 + 440*times**2])
        arcs = flights(points)
        self.assertEqual(len(arcs), 1)
        self.assertAlmostEqual(arcs[0]['apex'], 10)
        events = combine(arcs, [])
        self.assertTrue(events[0]['needsReview'])
        points[:, 2] = 70
        self.assertEqual(flights(points), [])

    def test_grouped_free_throws_preserve_points(self):
        arcs = [dict(apex=t, x=700, y=130, vx=250) for t in (3, 15)]
        for points in [1, 2]:
            make = dict(t=16, scoreChangeTime=17.5, team='home', shotType='FT' if points == 1 else '2P',
                        points=points, outcome='made', needsReview=True, reviewReason='scoreboard_only')
            events = combine(arcs, [make])
            self.assertEqual([e['shotType'] for e in events], ['FT', 'FT'])
            self.assertTrue(all(e['needsReview'] for e in events))
            self.assertEqual(sum(e['points'] for e in events if e['outcome'] == 'made'), points)

    def test_delayed_single_point_goes_to_the_ball_seen_below_the_rim(self):
        make = dict(t=16, scoreChangeTime=17.5, team='home', shotType='FT', points=1,
                    outcome='made', needsReview=True, reviewReason='scoreboard_only')
        for first, last, expected in [(True, False, ['made', 'miss']),
                                      (False, True, ['miss', 'made']),
                                      (False, False, ['miss', 'made'])]:
            arcs = [dict(apex=t, x=700, y=130, vx=250, through=seen)
                    for t, seen in [(3, first), (15, last)]]
            events = combine(arcs, [make])
            self.assertEqual([e['outcome'] for e in events], expected)
            self.assertTrue(all(e['needsReview'] for e in events))
            self.assertEqual(next(e for e in events if e['outcome'] == 'made')['scoreChangeTime'], 17.5)

    def test_pairing_uses_the_board_when_camera_pans(self):
        arcs = [dict(apex=t, x=x, y=100, vx=300, side=1, rimOffset=-145, scale=1.0)
                for t, x in [(3, 500), (15, 700)]]
        make = dict(t=16, scoreChangeTime=17.5, team='home', shotType='2P', points=2,
                    outcome='made', needsReview=True, reviewReason='scoreboard_only')
        self.assertEqual([e['shotType'] for e in combine(arcs, [make])], ['FT', 'FT'])
        arcs[0]['side'] = 0
        self.assertEqual(combine(arcs, [make])[-1]['shotType'], '2P')

    def test_three_pointer_does_not_absorb_an_earlier_attempt(self):
        arcs = [dict(apex=t, x=700, y=90, vx=250) for t in (3, 15)]
        make = dict(t=16, scoreChangeTime=17.5, team='home', shotType='3P', points=3,
                    outcome='made', needsReview=True, reviewReason='scoreboard_only')
        events = combine(arcs, [make])
        self.assertEqual([e['outcome'] for e in events], ['miss', 'made'])
        self.assertEqual([e['needsReview'] for e in events], [True, False])



