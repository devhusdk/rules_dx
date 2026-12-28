package mixed_test

import data.mixed

test_deny if {
	count(mixed.deny) == 1 with input as {"bad": true}
}
