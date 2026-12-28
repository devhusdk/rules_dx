import unittest

from shop.cart import add


class CartTest(unittest.TestCase):
    def test_add(self):
        self.assertEqual(add(1, 2), 3)
