/// <reference types="node" />
import assert from "node:assert/strict";
import { test } from "node:test";
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import {
	AccountService,
	GetAccountResponseSchema,
} from "../../../../typescript/tests/fixtures/proto/_virtual_imports/account_proto/fixture/v1/account_pb.js";

test("a message from another package holds one from a third package", () => {
	const response = create(GetAccountResponseSchema, { owner: { name: "dx" } });
	const decoded = fromBinary(
		GetAccountResponseSchema,
		toBinary(GetAccountResponseSchema, response),
	);
	assert.equal(decoded.owner?.name, "dx");
	assert.equal(
		AccountService.method.getAccount.output,
		GetAccountResponseSchema,
	);
});
