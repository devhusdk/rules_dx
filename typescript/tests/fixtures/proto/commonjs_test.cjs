"use strict";

const assert = require("node:assert/strict");
const { test } = require("node:test");
const { create, fromBinary, toBinary } = require("@bufbuild/protobuf");
const {
	EventSchema,
} = require("./_virtual_imports/event_proto/fixture/v1/event_pb.js");

test("a CommonJS package requires modules that require each other", () => {
	const event = create(EventSchema, { actor: { name: "dx" } });
	const decoded = fromBinary(EventSchema, toBinary(EventSchema, event));
	assert.equal(decoded.actor.name, "dx");
});
