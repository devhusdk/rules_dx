package cli

import kotlin.system.exitProcess

/** Runs the grades command and exits with its code. */
fun main(args: Array<String>) {
    exitProcess(
        Cli.run(args = args.toList(), env = System.getenv(), out = System.out, err = System.err)
    )
}
