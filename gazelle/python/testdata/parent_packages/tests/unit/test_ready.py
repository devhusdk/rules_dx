import unittest

from shop.api import client

from service import run


class ReadyTest(unittest.TestCase):
    def test_ready(self):
        self.assertTrue(client.NAME and run)
