/// <reference types="node" />
import assert from "node:assert/strict";
import { test } from "node:test";
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { BuildSchema } from "./_virtual_imports/build_proto/fixture/v1/build_pb.js";

test("a message holds messages from protos of other modules", () => {
	const build = create(BuildSchema, {
		lastEvent: {
			payload: {
				case: "structuredCommandLine",
				value: { commandLineLabel: "canonical" },
			},
		},
	});
	const decoded = fromBinary(BuildSchema, toBinary(BuildSchema, build));
	const payload = decoded.lastEvent?.payload;
	assert.ok(payload?.case === "structuredCommandLine");
	assert.equal(payload.value.commandLineLabel, "canonical");
});
