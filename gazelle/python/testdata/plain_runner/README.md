# Plain Runner

A test file that starts its own tests with `unittest.main()` gets the plain
runner. A test file that only defines tests gets pytest, also when an earlier
run gave it the plain runner, because running it as a script tests nothing.
Handwritten scripts keep the plain runner.
