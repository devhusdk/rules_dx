#!/usr/bin/env node
declare const process: { stdout: { write: (text: string) => void } };

export const greeting = "hello from a program";

process.stdout.write(`${greeting}\n`);
