import pad from '#pad';
import { greet } from '#lib/greet/greet.js';
import logo from '#lib/logo.svg';

export const message = greet(pad(logo, 8));
