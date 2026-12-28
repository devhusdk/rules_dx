"""Print the total of a cart."""

from pytest import approx

from shop.pricing import total

if __name__ == "__main__":
    print(total([1, 2]) == approx(3))
