package conformance.v0_test

import data.conformance.v0

test_deny {
	count(v0.deny) == 1 with input as {"bad": true}
}
