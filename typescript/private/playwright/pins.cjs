"use strict";

function unpinned(report) {
	const names = new Set(
		Array.from(
			report.matchAll(/[\\/]browsers[\\/](firefox|webkit)-\d+[\\/]/g),
			(match) => match[1],
		),
	);
	if (names.size === 0) {
		return null;
	}
	return (
		`typescript_playwright_test has only Chromium, not ${[...names].sort((a, b) => a.localeCompare(b)).join(" or ")}: ` +
		"remove those projects from the config, or pass --project; `playwright install` has no effect here"
	);
}

module.exports = { unpinned };
