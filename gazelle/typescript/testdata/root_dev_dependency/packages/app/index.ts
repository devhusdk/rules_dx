import chalk from "chalk";
import isOdd from "is-odd";

export const paint = (n: number): string => (isOdd(n) ? chalk.red(n) : chalk.green(n));
