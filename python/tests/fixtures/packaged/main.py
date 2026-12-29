import coverage

from python.tests.fixtures.hello.hello import greet

print(coverage.__name__, greet.__name__)
