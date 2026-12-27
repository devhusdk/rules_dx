import process from "node:process";
import { shout } from "./shout.mjs";

process.stdout.write(`${shout("dx")}\n`);
