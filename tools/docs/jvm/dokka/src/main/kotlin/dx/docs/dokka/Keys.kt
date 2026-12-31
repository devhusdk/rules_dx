package dx.docs.dokka

import org.jetbrains.dokka.links.Callable
import org.jetbrains.dokka.links.DRI
import org.jetbrains.dokka.links.JavaClassReference
import org.jetbrains.dokka.links.Nullable
import org.jetbrains.dokka.links.PointingToDeclaration
import org.jetbrains.dokka.links.RecursiveType
import org.jetbrains.dokka.links.StarProjection
import org.jetbrains.dokka.links.TypeConstructor
import org.jetbrains.dokka.links.TypeParam
import org.jetbrains.dokka.links.TypeReference
import org.jetbrains.dokka.links.Vararg

internal object Keys {
    private const val CONSTRUCTOR = "<init>"
    private const val ANY = "Any"

    fun erased(reference: TypeReference?): String =
        when (reference) {
            is TypeConstructor -> reference.fullyQualifiedName.substringAfterLast('.')
            is Nullable -> erased(reference.wrapped)
            is TypeParam -> reference.bounds.firstOrNull()?.let { erased(it) } ?: ANY
            is Vararg -> erased(reference.elementType) + "[]"
            is JavaClassReference -> reference.name.substringAfterLast('.')
            is RecursiveType,
            StarProjection,
            null -> ANY
        }

    fun overload(callable: Callable): List<String> =
        listOfNotNull(callable.receiver).map { erased(it) } + callable.params.map { erased(it) }

    fun classQualified(dri: DRI): String = join(dri.packageName.orEmpty(), dri.classNames)

    fun qualified(dri: DRI): String {
        val callable = dri.callable ?: return classQualified(dri)
        val name =
            if (callable.name == CONSTRUCTOR) {
                dri.classNames.orEmpty().substringAfterLast('.')
            } else {
                callable.name
            }
        return join(classQualified(dri), name)
    }

    fun linkTarget(dri: DRI): String? {
        val callable = dri.callable
        return when {
            dri.target !is PointingToDeclaration -> null
            callable == null -> classQualified(dri).ifEmpty { null }
            callable.isProperty -> propertyTarget(dri, callable)
            else -> qualified(dri) + "(" + overload(callable).joinToString(",") + ")"
        }
    }

    private fun propertyTarget(
        dri: DRI,
        property: Callable,
    ): String {
        val base = qualified(dri)
        val receiver = property.receiver ?: return base
        return "$base@${erased(receiver)}"
    }

    private fun join(left: String, right: String?): String =
        when {
            right.isNullOrEmpty() -> left
            left.isEmpty() -> right
            else -> "$left.$right"
        }
}
