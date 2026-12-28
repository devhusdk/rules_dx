package php

import (
	"maps"
	"slices"
	"testing"
)

func TestTestTargetName(t *testing.T) {
	for src, want := range map[string]string{
		"tests/GreeterTest.php":        "greeter_test",
		"test/FooBarTest.php":          "foo_bar_test",
		"tests/Sub/HTTPClientTest.php": "http_client_test",
		"tests/V2ParserTest.php":       "v2_parser_test",
		"Item/PriceTest.php":           "item_price_test",
		"RowTest.php":                  "row_test",
	} {
		got, err := TestTargetName(src)
		if err != nil || got != want {
			t.Errorf("TestTargetName(%q) = %q, %v, want %q", src, got, err, want)
		}
	}
}

func TestTestTargetNamesKeepClashingTestsApart(t *testing.T) {
	for name, tc := range map[string]struct {
		held, want map[string]string
	}{
		"no clash":                 {want: map[string]string{"tests/A/PairTest.php": "pair_test", "tests/SumTest.php": "sum_test"}},
		"same name in two folders": {want: map[string]string{"tests/A/PairTest.php": "a_pair_test", "tests/A/N/PairTest.php": "a_n_pair_test"}},
		"same name at the top":     {want: map[string]string{"tests/SumTest.php": "sum_test", "tests/A/SumTest.php": "a_sum_test"}},
		"same path in both trees":  {want: map[string]string{"tests/A/SumTest.php": "tests_a_sum_test", "test/A/SumTest.php": "test_a_sum_test"}},
		"existing target keeps its name": {
			held: map[string]string{"tests/SumTest.php": "sum_test"},
			want: map[string]string{"tests/SumTest.php": "sum_test", "tests/A/SumTest.php": "a_sum_test"},
		},
		"nested target keeps the plain name": {
			held: map[string]string{"tests/A/SumTest.php": "sum_test"},
			want: map[string]string{"tests/A/SumTest.php": "sum_test", "tests/B/SumTest.php": "b_sum_test"},
		},
		"new top test beside a nested holder": {
			held: map[string]string{"tests/A/SumTest.php": "sum_test"},
			want: map[string]string{"tests/A/SumTest.php": "sum_test", "tests/SumTest.php": "tests_sum_test"},
		},
	} {
		got, err := testTargetNames(slices.Sorted(maps.Keys(tc.want)), func(src string) []string {
			if held := tc.held[src]; held != "" {
				return []string{held}
			}
			return nil
		})
		if err != nil || !maps.Equal(got, tc.want) {
			t.Errorf("%s: got %v, %v, want %v", name, got, err, tc.want)
		}
	}
}

func TestIsStdLib(t *testing.T) {
	for name, want := range map[string]bool{
		"Exception": true, "ArrayObject": true, "strlen": true, "PHP_EOL": true, "exception": true,
		`App\Exception`: false, "Greeter": false, `PHPUnit\Framework\TestCase`: false, "": false,
	} {
		if got := IsStdLib(name); got != want {
			t.Errorf("IsStdLib(%q) = %v, want %v", name, got, want)
		}
	}
}

func TestIsTestSource(t *testing.T) {
	for name, want := range map[string]bool{"FooTest.php": true, "Test.php": false, "Foo.php": false, "FooTest.phpt": false} {
		if got := isTestSource(name); got != want {
			t.Errorf("isTestSource(%q) = %v, want %v", name, got, want)
		}
	}
}
