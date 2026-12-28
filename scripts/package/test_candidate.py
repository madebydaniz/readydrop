import copy
import unittest

from candidate import OWNER, REPO, REPO_ID, completed, event_scope, recipient, required, validated

SHA = 'a' * 40


class Delivery(unittest.TestCase):
    def setUp(self):
        self.jobs = [dict(name=name, run_id=1, head_sha=SHA, status='completed',
                          conclusion='success', steps=[dict(name=s, conclusion='success') for s in
                          ('Integrity', 'Installation', 'Upgrade and launch', 'Runtime verified')])
                     for name in required('full')]

    def test_incomplete_or_wrong_execution(self):
        completed(self.jobs, required('full'), SHA, 1)
        for key, values in [('conclusion', ('failure', 'cancelled', 'timed_out', 'skipped', None)),
                            ('status', ('queued', 'in_progress')), ('head_sha', ('b'*40,)),
                            ('run_id', (2,))]:
            for value in values:
                jobs = copy.deepcopy(self.jobs)
                jobs[-1][key] = value
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    completed(jobs, required('full'), SHA, 1)
        for jobs in [self.jobs[1:], self.jobs[:-1], self.jobs + self.jobs]:
            with self.assertRaises(ValueError):
                completed(jobs, required('full'), SHA, 1)

    def test_step_gate_including_failed_install_or_upgrade(self):
        self.assertTrue(validated(self.jobs, 'full', SHA, 1))
        self.assertFalse(validated(self.jobs[:-2], 'full', SHA, 1))
        self.assertTrue(validated(self.jobs[:5], 'linux', SHA, 1))
        for index in range(4):
            for state in ('failure', 'skipped', 'cancelled', 'timed_out'):
                jobs = copy.deepcopy(self.jobs)
                jobs[-1]['steps'][index]['conclusion'] = state
                with self.assertRaises(ValueError):
                    validated(jobs, 'full', SHA, 1)

    def test_owner_ref_only(self):
        event = dict(sender=dict(id=OWNER), repository=dict(id=REPO_ID, full_name=REPO),
                     before='0'*40, created=True, forced=False, deleted=False,
                     ref='refs/heads/qa/linux/'+SHA, after=SHA)
        self.assertEqual(event_scope(event, SHA), 'linux')
        self.assertEqual(event_scope({**event, 'ref': event['ref']+'-2'}, SHA), 'linux')
        for k, v in [('after', '0'*40), ('ref', 'refs/heads/develop'), ('created', False),
                     ('forced', True), ('sender', {'id': 42}), ('repository', {'id': 42})]:
            with self.assertRaises(ValueError):
                event_scope({**event, k:v}, SHA)

    def test_missing_invalid_or_unpinned(self):
        for value in ('', 'invalid', 'age1'+'x'*58):
            with self.assertRaises(ValueError):
                recipient(value)
