package dx.docs.dokka

import org.jetbrains.dokka.model.Bound
import org.jetbrains.dokka.model.Contravariance
import org.jetbrains.dokka.model.Covariance
import org.jetbrains.dokka.model.DefinitelyNonNullable
import org.jetbrains.dokka.model.Dynamic
import org.jetbrains.dokka.model.FunctionalTypeConstructor
import org.jetbrains.dokka.model.GenericTypeConstructor
import org.jetbrains.dokka.model.Invariance
import org.jetbrains.dokka.model.JavaObject
import org.jetbrains.dokka.model.Nullable
import org.jetbrains.dokka.model.PrimitiveJavaType
import org.jetbrains.dokka.model.Projection
import org.jetbrains.dokka.model.Star
import org.jetbrains.dokka.model.TypeAliased
import org.jetbrains.dokka.model.TypeParameter
import org.jetbrains.dokka.model.UnresolvedBound
import org.jetbrains.dokka.model.Variance
import org.jetbrains.dokka.model.Void

internal object Types {
    fun text(projection: Projection): String =
        when (projection) {
            is Bound -> bound(projection)
            is Variance<*> -> variance(projection)
            is Star -> "*"
        }

    private fun bound(type: Bound): String =
        when (type) {
            is GenericTypeConstructor -> named(type.dri.classNames, type.projections)
            is FunctionalTypeConstructor -> function(type)
            is Nullable -> text(type.inner) + "?"
            is DefinitelyNonNullable -> text(type.inner) + " & Any"
            is TypeAliased -> text(type.typeAlias)
            is TypeParameter -> type.name
            is Void -> "Unit"
            is Dynamic -> "dynamic"
            is JavaObject -> "Any"
            is PrimitiveJavaType -> type.name
            is UnresolvedBound -> type.name
        }

    private fun variance(projection: Variance<*>): String =
        when (projection) {
            is Covariance<*> -> "out " + text(projection.inner)
            is Contravariance<*> -> "in " + text(projection.inner)
            is Invariance<*> -> text(projection.inner)
        }

    fun unresolved(projection: Projection?): String? =
        when (projection) {
            null,
            is Star -> null
            is Bound -> unresolvedBound(projection)
            is Variance<*> -> unresolved(projection.inner)
        }

    private fun unresolvedBound(type: Bound): String? =
        when (type) {
            is UnresolvedBound -> type.name
            is GenericTypeConstructor -> firstUnresolved(type.projections)
            is FunctionalTypeConstructor -> firstUnresolved(type.projections)
            is Nullable -> unresolved(type.inner)
            is DefinitelyNonNullable -> unresolved(type.inner)
            is TypeAliased -> unresolved(type.typeAlias) ?: unresolved(type.inner)
            is TypeParameter,
            is Void,
            is Dynamic,
            is JavaObject,
            is PrimitiveJavaType -> null
        }

    private fun firstUnresolved(list: List<Projection>): String? = list.firstNotNullOfOrNull {
        unresolved(it)
    }

    private fun named(classNames: String?, arguments: List<Projection>): String {
        val simple = classNames.orEmpty().substringAfterLast('.')
        if (arguments.isEmpty()) {
            return simple
        }
        return simple + arguments.joinToString(", ", "<", ">") { text(it) }
    }

    private fun function(type: FunctionalTypeConstructor): String {
        val all = type.projections
        if (all.isEmpty()) {
            return "() -> Unit"
        }
        val parameters = all.dropLast(1).joinToString(", ", "(", ")") { text(it) }
        return parameters + " -> " + text(all.last())
    }
}
