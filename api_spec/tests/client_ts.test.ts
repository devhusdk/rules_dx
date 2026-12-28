/// <reference types="node" />
import { createClient, OPERATIONS } from "./client.js";
import type { Ops } from "./client.js";

import { test } from "node:test";

function equal(actual: unknown, expected: unknown): void {
	if (actual !== expected) {
		throw new Error(`want ${String(expected)} got ${String(actual)}`);
	}
}

const sent = { id: "7", total: 12 };

test("getOrder decodes the fixture response", async () => {
	const requested: string[] = [];
	const fixture = ((input: unknown): Promise<Response> => {
		requested.push(String(input));
		return Promise.resolve(
			new Response(JSON.stringify(sent), {
				status: 200,
				headers: { "content-type": "application/json" },
			}),
		);
	}) as typeof fetch;
	const api = createClient<Ops>(OPERATIONS, {
		serverUrl: "http://shop.test",
		fetch: fixture,
	});
	const order = await api.getOrder({ path: { orderId: "7" } });
	equal(requested.length, 1);
	equal(requested[0], "http://shop.test/orders/7");
	equal(order.id, sent.id);
	equal(order.total, sent.total);
});
