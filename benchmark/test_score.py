import unittest

from score import evaluate, match_pairs, nearby_stages


class ScoreTests(unittest.TestCase):
    def test_nearby_stages_exclude_alternate_run(self):
        log = 'live ball t=3.0\nlive miss_reject t=3.5\nlive comparison start\nlive OK t=3.0'
        for encoding in ['utf-16', 'utf-8']:
            self.assertEqual(nearby_stages(log.encode(encoding), [3, 7], 1), ['miss_reject', 'no_trace'])

    def test_close_attempts(self):
        self.assertEqual(match_pairs([1, 3], [0, 1.5], 1.5), [(0, 0), (1, 1)])
        self.assertEqual(match_pairs([1, 3], [2.9], 2), [(0, 1)])
        self.assertEqual(match_pairs([1], [0.9, 1.5], 1), [(0, 0)])

    def test_window_is_half_open_and_independent_of_tolerance(self):
        gt = [{'t': t} for t in [9, 10, 19, 20]]
        for tol in [1, 2]:
            r = evaluate(gt, [{'t': 0}], 10, tol, 10)
            self.assertEqual((r['window_gt'], r['tp'], r['fn']), (2, 1, 1))
            self.assertIsNone(r['outcome_accuracy_tp'])
            self.assertIsNone(r['fully_correct_rate'])
        self.assertEqual(evaluate(gt, [], 10, 1, 10)['fn'], 2)
        with self.assertRaises(ValueError):
            evaluate(gt, [], 10, 1, 0)

    def test_review_cannot_hide_errors_or_missed_attempts(self):
        gt = [{'t': t, 'shot_type': '2P', 'outcome': 'made'} for t in [2, 5, 8]]
        pred = [{'t': 2, 'shotType': '2P', 'outcome': 'made'},
                {'t': 5, 'shotType': '3P', 'outcome': 'made', 'needsReview': True},
                {'t': 10, 'needsReview': True}]
        r = evaluate(gt, pred, 0, 1, 12)
        self.assertEqual(r['fully_correct_rate'], 1 / 3)
        self.assertEqual(r['review']['automatic_precision'], 1)
        self.assertEqual(r['review']['automatic_coverage'], 1 / 3)
        self.assertEqual(r['review']['errors_flagged'], 2)
        pred[0]['needsReview'] = True
        reviewed = evaluate(gt, pred, 0, 1, 12)
        self.assertEqual(reviewed['fully_correct_rate'], r['fully_correct_rate'])
        self.assertIsNone(reviewed['review']['automatic_precision'])
        self.assertEqual(reviewed['review']['automatic_coverage'], 0)

    def test_free_throws_unknown_types_and_misses(self):
        gt = [{'t': 1, 'shot_type': 'FT', 'outcome': 'made'},
              {'t': 4, 'shot_type': '3P', 'outcome': 'miss'},
              {'t': 8, 'shot_type': '2P', 'outcome': 'miss'}]
        r = evaluate(gt, [{'t': 1, 'shotType': 'FT', 'outcome': 'made'}, {'t': 4}], 0, 1, 10)
        self.assertEqual(r['type_matrix']['3P']['unknown'], 1)
        self.assertEqual(r['type_matrix']['2P']['undetected'], 1)
        self.assertEqual(r['type_tp_2p3p'], 1)
        self.assertEqual(r['fully_correct_rate'], 1 / 3)
        self.assertEqual(r['f1'], 0.8)




