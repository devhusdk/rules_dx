"use strict";

const process = require("process");

function verdict(needs, required, skippable) {
  const bad = [];
  for (const [job, { result }] of Object.entries(needs)) {
    const skipOk = !required.includes(job) && (skippable.includes("all") || skippable.includes(job));
    if (result === "success" || (result === "skipped" && skipOk)) {
      continue;
    }
    bad.push(`${job}=${result}`);
  }
  for (const job of required) {
    if (!(job in needs)) {
      bad.push(`${job}=missing`);
    }
  }
  return bad;
}

if (require.main === module) {
  const needs = JSON.parse(process.env.INPUT_NEEDS || "{}");
  const list = (text) => (text || "").split(",").map((s) => s.trim()).filter(Boolean);
  const bad = verdict(needs, list(process.env.INPUT_REQUIRED), list(process.env.INPUT_SKIPPABLE));
  if (bad.length > 0) {
    process.stdout.write(`::error::a needed job did not succeed: ${bad.join(" ")}\n`);
    process.exit(1);
  }
  process.stdout.write(`needs: ${Object.entries(needs).map(([job, { result }]) => `${job}=${result}`).join(" ")}\n`);
}

module.exports = { verdict };
