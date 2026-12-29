import { test } from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { createServer } from "node:https";
import { join } from "node:path";

const BYTE_VALUES = 256;
const SHORT_LENGTHS = 128;
const BASE64_LINE = /.{1,64}/g;

const TAG = {
	boolean: 0x01,
	integer: 0x02,
	bitString: 0x03,
	octetString: 0x04,
	oid: 0x06,
	utf8String: 0x0c,
	utcTime: 0x17,
	generalizedTime: 0x18,
	sequence: 0x30,
	set: 0x31,
	version: 0xa0,
	extensions: 0xa3,
};

function lengthBytes(length) {
	if (length < SHORT_LENGTHS) {
		return [length];
	}
	const bytes = [];
	for (let rest = length; rest > 0; rest = Math.floor(rest / BYTE_VALUES)) {
		bytes.unshift(rest % BYTE_VALUES);
	}
	return [SHORT_LENGTHS + bytes.length, ...bytes];
}

function der(tag, ...parts) {
	const body = Buffer.concat(parts);
	return Buffer.concat([Buffer.from([tag, ...lengthBytes(body.length)]), body]);
}

const sequence = (...parts) => der(TAG.sequence, ...parts);
const hex = (tag, digits) => der(tag, Buffer.from(digits, "hex"));
const text = (tag, value) => der(tag, Buffer.from(value));

const ED25519 = sequence(hex(TAG.oid, "2b6570"));
const COMMON_NAME = hex(TAG.oid, "550403");
const BASIC_CONSTRAINTS = hex(TAG.oid, "551d13");
const TRUE = hex(TAG.boolean, "ff");
const VERSION_3 = der(TAG.version, hex(TAG.integer, "02"));
const VALIDITY = sequence(
	text(TAG.utcTime, "000101000000Z"),
	text(TAG.generalizedTime, "99991231235959Z"),
);
const AUTHORITY = der(
	TAG.extensions,
	sequence(
		sequence(BASIC_CONSTRAINTS, TRUE, der(TAG.octetString, sequence(TRUE))),
	),
);

const name = (common) =>
	sequence(der(TAG.set, sequence(COMMON_NAME, text(TAG.utf8String, common))));

function certificate({
	serial,
	subject,
	issuer,
	publicKey,
	issuerKey,
	extensions = [],
}) {
	const body = sequence(
		VERSION_3,
		hex(TAG.integer, serial),
		ED25519,
		name(issuer),
		VALIDITY,
		name(subject),
		publicKey.export({ type: "spki", format: "der" }),
		...extensions,
	);
	const signature = der(
		TAG.bitString,
		Buffer.from([0]),
		sign(null, body, issuerKey),
	);
	const lines = sequence(body, ED25519, signature)
		.toString("base64")
		.match(BASE64_LINE);
	return `-----BEGIN CERTIFICATE-----\n${lines.join("\n")}\n-----END CERTIFICATE-----\n`;
}

function untrustedChain() {
	const root = generateKeyPairSync("ed25519");
	const leaf = generateKeyPairSync("ed25519");
	const leafCertificate = certificate({
		serial: "02",
		subject: "localhost",
		issuer: "root",
		publicKey: leaf.publicKey,
		issuerKey: root.privateKey,
	});
	const rootCertificate = certificate({
		serial: "01",
		subject: "root",
		issuer: "root",
		publicKey: root.publicKey,
		issuerKey: root.privateKey,
		extensions: [AUTHORITY],
	});
	return {
		key: leaf.privateKey.export({ type: "pkcs8", format: "pem" }),
		cert: leafCertificate + rootCertificate,
	};
}

test("pnpm fails when the registry certificate is untrusted", async () => {
	const server = createServer(untrustedChain(), (_request, response) =>
		response.end("{}"),
	);
	await new Promise((listening) => server.listen(0, "127.0.0.1", listening));
	const project = mkdtempSync(join(process.env.TEST_TMPDIR, "project-"));
	writeFileSync(
		join(project, "package.json"),
		JSON.stringify({ dependencies: { zod: "4.0.0" } }),
	);
	const pnpm = join(
		process.env.RUNFILES_DIR,
		process.env.DX_PNPM,
		"dist",
		"pnpm.cjs",
	);
	const registry = `--registry=https://127.0.0.1:${server.address().port}/`;

	const { code, output } = await new Promise((done) =>
		execFile(
			process.execPath,
			[pnpm, "install", "--ignore-workspace", "--lockfile-only", registry],
			{
				cwd: project,
				env: {
					...process.env,
					HOME: project,
					npm_config_update_notifier: "false",
				},
			},
			(error, stdout, stderr) =>
				done({ code: error ? error.code : 0, output: stdout + stderr }),
		),
	);
	server.close();

	assert.equal(code, 1, output);
	assert.match(
		output,
		/ERR_PNPM_META_FETCH_FAIL[\s\S]*self-signed certificate in certificate chain/,
	);
});
