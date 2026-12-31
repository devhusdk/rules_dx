package ksp

import com.google.devtools.ksp.processing.Dependencies
import com.google.devtools.ksp.processing.Resolver
import com.google.devtools.ksp.processing.SymbolProcessor
import com.google.devtools.ksp.processing.SymbolProcessorEnvironment
import com.google.devtools.ksp.processing.SymbolProcessorProvider
import com.google.devtools.ksp.symbol.KSAnnotated

internal class GreetingProcessorProvider : SymbolProcessorProvider {
    override fun create(environment: SymbolProcessorEnvironment): SymbolProcessor =
        GreetingProcessor(environment)
}

private class GreetingProcessor(private val environment: SymbolProcessorEnvironment) :
    SymbolProcessor {
    private var isWritten = false

    override fun process(resolver: Resolver): List<KSAnnotated> {
        if (!isWritten) {
            isWritten = true
            environment.codeGenerator
                .createNewFile(Dependencies(false), "ksp", "Greeting")
                .bufferedWriter()
                .use { it.write("""package ksp; fun greeting(): String = "hello"""") }
        }
        return emptyList()
    }
}
