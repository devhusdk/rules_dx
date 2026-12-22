/// <reference types="node" />
import assert from "node:assert/strict";
import { test } from "node:test";
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { timestampFromMs } from "@bufbuild/protobuf/wkt";
import { EventSchema } from "./_virtual_imports/event_proto/fixture/v1/event_pb.js";

test("an event holds messages from another proto_library and the runtime", () => {
	const event = create(EventSchema, {
		at: timestampFromMs(1000),
		actor: { name: "dx" },
	});
	const decoded = fromBinary(EventSchema, toBinary(EventSchema, event));
	assert.equal(decoded.at?.seconds, 1n);
	assert.equal(decoded.actor?.name, "dx");
});
