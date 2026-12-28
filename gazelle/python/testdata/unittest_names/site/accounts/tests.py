from django.test import TestCase


class AccountTest(TestCase):
    def test_sum(self):
        self.assertEqual(1 + 1, 2)
