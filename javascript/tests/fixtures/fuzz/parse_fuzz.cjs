"use strict";

module.exports.fuzz = function fuzz(data) {
	if (String.fromCharCode(...data.subarray(0, 2)) === "FU") {
		throw new Error("found FU");
	}
};
