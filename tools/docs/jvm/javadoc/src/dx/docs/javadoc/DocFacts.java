package dx.docs.javadoc;

import com.sun.source.doctree.DocTree;
import com.sun.source.doctree.EndElementTree;
import com.sun.source.doctree.EntityTree;
import com.sun.source.doctree.ParamTree;
import com.sun.source.doctree.StartElementTree;

/** Reads single facts off doc trees. */
final class DocFacts {
  private DocFacts() {}

  static DocTree.Kind kindOf(final DocTree tree) {
    return tree.getKind();
  }

  static String nameOf(final ParamTree param) {
    return String.valueOf(param.getName().getName());
  }

  static String nameOf(final EntityTree tree) {
    return String.valueOf(tree.getName());
  }

  static String nameOf(final StartElementTree tree) {
    return String.valueOf(tree.getName());
  }

  static String nameOf(final EndElementTree tree) {
    return String.valueOf(tree.getName());
  }
}
