package dx.docs.dokka

import dx.docs.jvm.ApiRecordWriter
import org.jetbrains.dokka.base.signatures.SignatureProvider
import org.jetbrains.dokka.links.DRI
import org.jetbrains.dokka.model.DAnnotation
import org.jetbrains.dokka.model.DClass
import org.jetbrains.dokka.model.DClasslike
import org.jetbrains.dokka.model.DEnum
import org.jetbrains.dokka.model.DEnumEntry
import org.jetbrains.dokka.model.DFunction
import org.jetbrains.dokka.model.DInterface
import org.jetbrains.dokka.model.DModule
import org.jetbrains.dokka.model.DObject
import org.jetbrains.dokka.model.DPackage
import org.jetbrains.dokka.model.DProperty
import org.jetbrains.dokka.model.DTypeAlias
import org.jetbrains.dokka.model.WithCompanion
import org.jetbrains.dokka.model.WithConstructors
import org.jetbrains.dokka.model.WithGenerics
import org.jetbrains.dokka.model.WithScope
import org.jetbrains.dokka.model.WithSupertypes
import org.jetbrains.dokka.model.WithTypealiases

internal class Extractor(
    private val signatures: SignatureProvider,
    private val files: SourceMap,
) {
    private val symbols = ArrayList<ApiRecordWriter.Symbol>()
    private val visited = HashSet<DRI>()
    private val problems = Problems(files)

    val messages: List<String>
        get() = problems.messages

    fun extract(module: DModule): List<ApiRecordWriter.Symbol> {
        for (pack in module.packages) {
            packageOf(pack)
        }
        return symbols
    }

    private fun packageOf(pack: DPackage) {
        val name = pack.packageName
        if (name.isEmpty()) {
            return
        }
        val before = symbols.size
        members(pack, name, name)
        (pack as WithTypealiases).typealiases.forEach { alias(it, name) }
        if (symbols.size == before) {
            return
        }
        val file = symbols.subList(before, symbols.size).minOf { it.file }
        symbols.add(
            ApiRecordWriter.Symbol.builder(
                    name,
                    "package",
                    "package $name",
                    Docs.render(one(pack.documentation)).body,
                    file,
                    1,
                )
                .build()
        )
    }

    private fun members(
        scope: WithScope,
        owner: String,
        container: String,
    ) {
        val isEnum = scope is DEnum
        scope.functions
            .filterNot { isEnum && it.name in ENUM_FUNCTIONS }
            .forEach {
                function(item = it, container = container, constructor = false, owner = null)
            }
        scope.properties
            .filterNot { isEnum && it.name == "entries" }
            .forEach { property(it, container) }
        scope.classlikes.forEach { classlike(it, owner) }
    }

    private fun classlike(
        item: DClasslike,
        container: String,
    ) {
        if (!isPublic(item) || !visited.add(item.dri)) {
            return
        }
        val qualified = Keys.classQualified(item.dri)
        val located = problems.locate(item, qualified) ?: return
        val doc = Docs.render(one(item.documentation))
        val supers = supertypesOf(item, qualified)
        symbols.add(
            ApiRecordWriter.Symbol.builder(
                    qualified,
                    kindOf(item),
                    signatures.text(item),
                    doc.body,
                    located.first,
                    located.second,
                )
                .withMemberOf(container.ifEmpty { null })
                .withImplements(supers)
                .build()
        )
        if (item is WithConstructors) {
            item.constructors.forEach {
                function(item = it, container = qualified, constructor = true, owner = doc)
            }
        }
        val companion = (item as? WithCompanion)?.companion
        if (companion != null) {
            classlike(companion, qualified)
        }
        if (item is DEnum) {
            item.entries.forEach { entry(it, qualified, located) }
        }
        members(item, qualified, qualified)
        if (item is WithTypealiases) {
            item.typealiases.forEach { alias(it, qualified) }
        }
    }

    private fun supertypesOf(
        item: DClasslike,
        qualified: String,
    ): List<String> {
        val supers = ArrayList<String>()
        if (item is WithSupertypes) {
            for (type in one(item.supertypes).orEmpty()) {
                problems.checkType(type.typeConstructor, qualified)
                val name = Keys.classQualified(type.typeConstructor.dri)
                if (name !in IGNORED_SUPERTYPES) {
                    supers.add(name)
                }
            }
        }
        if (item is WithGenerics) {
            item.generics.forEach { generic ->
                generic.bounds.forEach { problems.checkType(it, qualified) }
            }
        }
        return supers
    }

    private fun entry(
        item: DEnumEntry,
        owner: String,
        enumAt: Pair<String, Int>,
    ) {
        val qualified = "$owner.${item.name}"
        val line = files.lineMentioning(enumAt.first, enumAt.second, item.name)
        symbols.add(
            ApiRecordWriter.Symbol.builder(
                    qualified,
                    "enum_constant",
                    item.name,
                    Docs.render(one(item.documentation)).body,
                    enumAt.first,
                    line,
                )
                .withMemberOf(owner)
                .build()
        )
    }

    private fun alias(
        item: DTypeAlias,
        container: String,
    ) {
        if (!isPublic(item)) {
            return
        }
        val qualified = Keys.qualified(item.dri)
        val located = problems.locate(item, qualified) ?: return
        problems.checkType(one(item.underlyingType), qualified)
        symbols.add(
            ApiRecordWriter.Symbol.builder(
                    qualified,
                    "typealias",
                    signatures.text(item),
                    Docs.render(one(item.documentation)).body,
                    located.first,
                    located.second,
                )
                .withMemberOf(container)
                .build()
        )
    }

    private fun function(
        item: DFunction,
        container: String,
        constructor: Boolean,
        owner: Doc?,
    ) {
        val callable = item.dri.callable
        if (!isPublic(item) || item.sources.isEmpty() || callable == null) {
            return
        }
        val qualified = Keys.qualified(item.dri)
        val located = problems.locate(item, qualified) ?: return
        val doc = Docs.render(one(item.documentation))
        problems.checkType(item.type, qualified)
        item.receiver?.let { problems.checkType(it.type, qualified) }
        item.generics.forEach { generic ->
            generic.bounds.forEach { problems.checkType(it, qualified) }
        }
        val params = parametersOf(item = item, qualified = qualified, doc = doc, owner = owner)
        val type = Types.text(item.type)
        val returns =
            if (constructor || type == "Unit") {
                null
            } else {
                ApiRecordWriter.Returns(type, doc.returns.orEmpty())
            }
        symbols.add(
            ApiRecordWriter.Symbol.builder(
                    qualified,
                    if (constructor) "constructor" else "function",
                    signatures.text(item),
                    doc.body,
                    located.first,
                    located.second,
                )
                .withOverload(Keys.overload(callable))
                .withParams(params)
                .withReturns(returns)
                .withMemberOf(container.ifEmpty { null })
                .build()
        )
    }

    private fun parametersOf(
        item: DFunction,
        qualified: String,
        doc: Doc,
        owner: Doc?,
    ): List<ApiRecordWriter.Param> =
        item.parameters.map { parameter ->
            problems.checkType(parameter.type, qualified)
            val name = parameter.name ?: "_"
            val text = (doc.params[name] ?: owner?.run { params[name] }).orEmpty()
            ApiRecordWriter.Param(name, Types.text(parameter.type), text)
        }

    private fun property(
        item: DProperty,
        container: String,
    ) {
        val callable = item.dri.callable
        if (!isPublic(item) || item.sources.isEmpty() || callable == null) {
            return
        }
        val qualified = Keys.qualified(item.dri)
        val located = problems.locate(item, qualified) ?: return
        problems.checkType(item.type, qualified)
        item.receiver?.let { problems.checkType(it.type, qualified) }
        val receiver = callable.receiver?.let { Keys.erased(it) }
        symbols.add(
            ApiRecordWriter.Symbol.builder(
                    qualified,
                    "property",
                    signatures.text(item),
                    Docs.render(one(item.documentation)).body,
                    located.first,
                    located.second,
                )
                .withMemberOf(container.ifEmpty { null })
                .withReceiver(receiver)
                .build()
        )
    }

    private companion object {
        val ENUM_FUNCTIONS = setOf("values", "valueOf")
        val IGNORED_SUPERTYPES =
            setOf(
                "kotlin.Any",
                "kotlin.Enum",
                "kotlin.Annotation",
                "java.lang.Object",
                "java.lang.Enum",
            )
    }
}

private fun kindOf(item: DClasslike): String =
    when (item) {
        is DInterface -> "interface"
        is DObject -> "object"
        is DEnum -> "enum"
        is DAnnotation -> "annotation"
        is DClass -> "class"
    }
