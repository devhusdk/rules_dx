package plain_test

import data.plain

test_deny if {
	count(plain.deny) == 1 with input as {"bad": true}
}
