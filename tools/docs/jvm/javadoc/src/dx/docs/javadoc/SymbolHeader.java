package dx.docs.javadoc;

import com.google.common.collect.ImmutableList;

record SymbolHeader(
    String kind, String qualified, ImmutableList<String> overload, String signature) {}
