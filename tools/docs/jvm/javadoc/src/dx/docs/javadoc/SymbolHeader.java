package dx.docs.javadoc;

import java.util.List;

/**
 * What identifies one record entry.
 *
 * @param kind the recorded kind
 * @param qualified the qualified name without an overload list
 * @param overload the overload list, or null
 * @param signature the declaration as shown
 */
record SymbolHeader(String kind, String qualified, List<String> overload, String signature) {}
