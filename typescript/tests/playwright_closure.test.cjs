"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const GLIBC =
	/^(ld-linux-.*\.so\.\d+|lib(c|m|dl|pthread|rt|resolv|util)\.so\.\d+)$/;
const DT_NEEDED = 1n;
const DT_STRTAB = 5n;
const PT_LOAD = 1;
const PT_DYNAMIC = 2;
const ELF_MAGIC = 0x7f454c46;
const ELF_MAGIC_BYTES = 4;
const HEADER = { phoff: 32, phentsize: 54, phnum: 56 };
const SEGMENT = { offset: 8, vaddr: 16, filesz: 32 };
const DYNAMIC_ENTRY = { value: 8, size: 16 };

function needed(file) {
	const bytes = fs.readFileSync(file);
	assert.equal(bytes.readUInt32BE(0), ELF_MAGIC, `${file} is an ELF file`);
	assert.equal(bytes[4], 2, `${file} is 64-bit`);
	assert.equal(bytes[5], 1, `${file} is little-endian`);
	const phoff = Number(bytes.readBigUInt64LE(HEADER.phoff));
	const phentsize = bytes.readUInt16LE(HEADER.phentsize);
	const phnum = bytes.readUInt16LE(HEADER.phnum);
	const loads = [];
	let dynamic = null;
	for (let i = 0; i < phnum; i += 1) {
		const at = phoff + i * phentsize;
		const segment = {
			type: bytes.readUInt32LE(at),
			offset: bytes.readBigUInt64LE(at + SEGMENT.offset),
			vaddr: bytes.readBigUInt64LE(at + SEGMENT.vaddr),
			filesz: bytes.readBigUInt64LE(at + SEGMENT.filesz),
		};
		if (segment.type === PT_LOAD) {
			loads.push(segment);
		}
		if (segment.type === PT_DYNAMIC) {
			dynamic = segment;
		}
	}
	if (dynamic === null) {
		return [];
	}
	const entries = [];
	for (
		let at = Number(dynamic.offset);
		at < Number(dynamic.offset + dynamic.filesz);
		at += DYNAMIC_ENTRY.size
	) {
		entries.push({
			tag: bytes.readBigInt64LE(at),
			value: bytes.readBigUInt64LE(at + DYNAMIC_ENTRY.value),
		});
	}
	const strtab = entries.find((entry) => entry.tag === DT_STRTAB).value;
	const load = loads.find(
		(segment) =>
			strtab >= segment.vaddr && strtab < segment.vaddr + segment.filesz,
	);
	const strings = Number(strtab - load.vaddr + load.offset);
	return entries
		.filter((entry) => entry.tag === DT_NEEDED)
		.map((entry) => {
			const start = strings + Number(entry.value);
			return bytes.toString("latin1", start, bytes.indexOf(0, start));
		});
}

const runfiles = process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR;
const marker = path.resolve(runfiles, process.env.DX_PLAYWRIGHT_MARKER);
const browsers = path.dirname(marker);
const closure = path.join(
	path.dirname(path.dirname(browsers)),
	process.env.DX_PLAYWRIGHT_CLOSURE_DIR,
	"lib",
);
const shipped = new Set(fs.readdirSync(closure));

const files = (directory) =>
	fs.readdirSync(directory).flatMap((entry) => {
		const file = path.join(directory, entry);
		return fs.statSync(file).isDirectory() ? files(file) : [file];
	});
const elf = (file) => {
	const handle = fs.openSync(file, "r");
	const magic = Buffer.alloc(ELF_MAGIC_BYTES);
	const read = fs.readSync(handle, magic, 0, magic.length, 0);
	fs.closeSync(handle);
	return read === magic.length && magic.readUInt32BE(0) === ELF_MAGIC;
};
const bundled = files(browsers).filter(elf);
const own = new Set(bundled.map((file) => path.basename(file)));
const subjects = bundled.concat(
	[...shipped].map((entry) => path.join(closure, entry)),
);
assert.ok(
	subjects.some((subject) => needed(subject).includes("libglib-2.0.so.0")),
	"the parser reads the browser's needed libraries",
);

assert.ok(
	!path.basename(browsers).startsWith("chromium") ||
		shipped.has("libsoftokn3.so"),
	"the closure ships the NSS modules that chromium loads at run time",
);

const outside = [];
for (const subject of subjects) {
	for (const library of needed(subject)) {
		if (!GLIBC.test(library) && !shipped.has(library) && !own.has(library)) {
			outside.push(`${path.basename(subject)} needs ${library}`);
		}
	}
}
assert.deepEqual(outside, []);
