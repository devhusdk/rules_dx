"use strict";

class FinishedReporter {
	onRunStart() {
		this.failUnfinished = () => {
			if (process.exitCode) {
				return;
			}
			process.stderr.write(
				`${process.env.TEST_TARGET}: the process ended before Jest had run every test. Remove the call of process.exit.\n`,
			);
			process.exitCode = 1;
		};
		process.on("exit", this.failUnfinished);
	}

	onRunComplete() {
		process.off("exit", this.failUnfinished);
	}
}

module.exports = FinishedReporter;
