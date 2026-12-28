package mixed

deny contains "bad" if input.bad

test_deny if count(deny) == 1 with input as {"bad": true}
