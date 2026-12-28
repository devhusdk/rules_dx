package common

import "testing"

func TestCallsJestTests(t *testing.T) {
	for _, tc := range []struct {
		name, content string
		want          bool
	}{
		{"test", "test('a', () => {});", true},
		{"only", "it.only('a', () => {});", true},
		{"table", "describe.each([1, 2])('a %i', (n) => { it('b', () => {}); });", true},
		{"tagged table", "test.each`a\n${1}`('a', () => {});", true},
		{"loop", "for (const n of [1]) { test(`a ${n}`, () => {}); }", true},
		{"callback", "[1].forEach((n) => { test(`a ${n}`, () => {}); });", true},
		{"typescript", "test('a', () => { const n: number = 1; expect(n as number).toBe(1); });", true},
		{"tsx", "it('a', () => { render(<Page />); });", true},
		{"helper", "export const shared = (name) => { test(name, () => {}); };", false},
		{"helper function", "export function shared() { it('a', () => {}); }", false},
		{"data", "export const price = { test: 1 };", false},
		{"regular expression", "export const odd = /a/.test('a');", false},
		{"setup", "beforeEach(() => {});", false},
		{"comment", "// test('a')\n", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := callsJestTests([]byte(tc.content)); got != tc.want {
				t.Errorf("callsJestTests(%q) = %v, want %v", tc.content, got, tc.want)
			}
		})
	}
}
