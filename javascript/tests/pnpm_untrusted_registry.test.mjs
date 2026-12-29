import { test } from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { createServer } from "node:https";
import { join } from "node:path";

const der = (tag, ...parts) => {
  const body = Buffer.concat(parts);
  const size = [];
  for (let rest = body.length; rest > 0; rest >>= 8) size.unshift(rest & 0xff);
  const length = body.length < 128 ? [body.length] : [0x80 | size.length, ...size];
  return Buffer.concat([Buffer.from([tag, ...length]), body]);
};
const sequence = (...parts) => der(0x30, ...parts);
const oid = (...bytes) => der(0x06, Buffer.from(bytes));
const ed25519 = sequence(oid(0x2b, 0x65, 0x70));
const name = (common) =>
  sequence(der(0x31, sequence(oid(0x55, 0x04, 0x03), der(0x0c, Buffer.from(common)))));
const validity = sequence(
  der(0x17, Buffer.from("000101000000Z")),
  der(0x18, Buffer.from("99991231235959Z")),
);
const authority = der(
  0xa3,
  sequence(
    sequence(oid(0x55, 0x1d, 0x13), der(0x01, Buffer.from([0xff])), der(0x04, sequence(der(0x01, Buffer.from([0xff]))))),
  ),
);

function certificate(serial, subject, issuer, publicKey, issuerKey, ...extensions) {
  const body = sequence(
    der(0xa0, der(0x02, Buffer.from([2]))),
    der(0x02, Buffer.from([serial])),
    ed25519,
    name(issuer),
    validity,
    name(subject),
    publicKey.export({ type: "spki", format: "der" }),
    ...extensions,
  );
  const signature = der(0x03, Buffer.from([0]), sign(null, body, issuerKey));
  const encoded = sequence(body, ed25519, signature).toString("base64");
  return `-----BEGIN CERTIFICATE-----\n${encoded}\n-----END CERTIFICATE-----\n`;
}

function untrustedChain() {
  const root = generateKeyPairSync("ed25519");
  const leaf = generateKeyPairSync("ed25519");
  return {
    key: leaf.privateKey.export({ type: "pkcs8", format: "pem" }),
    cert:
      certificate(2, "localhost", "root", leaf.publicKey, root.privateKey) +
      certificate(1, "root", "root", root.publicKey, root.privateKey, authority),
  };
}

test("pnpm fails when the registry certificate is untrusted", async () => {
  const server = createServer(untrustedChain(), (_request, response) => response.end("{}"));
  await new Promise((listening) => server.listen(0, "127.0.0.1", listening));
  const project = mkdtempSync(join(process.env.TEST_TMPDIR, "project-"));
  writeFileSync(join(project, "package.json"), JSON.stringify({ dependencies: { zod: "4.0.0" } }));
  const pnpm = join(process.env.RUNFILES_DIR, process.env.DX_PNPM, "dist", "pnpm.cjs");
  const registry = `--registry=https://127.0.0.1:${server.address().port}/`;

  const { code, output } = await new Promise((done) =>
    execFile(
      process.execPath,
      [pnpm, "install", "--lockfile-only", registry],
      { cwd: project, env: { ...process.env, HOME: project, npm_config_update_notifier: "false" } },
      (error, stdout, stderr) => done({ code: error ? error.code : 0, output: stdout + stderr }),
    ),
  );
  server.close();

  assert.equal(code, 1, output);
  assert.match(output, /ERR_PNPM_META_FETCH_FAIL[\s\S]*self-signed certificate in certificate chain/);
});
