package written_test

import data.written

test_deny if {
	count(written.deny) == 1 with input as {"bad": true}
}
