package dx.docs.javadoc;

import com.sun.source.doctree.DocTree;
import com.sun.source.doctree.EndElementTree;
import com.sun.source.doctree.EntityTree;
import com.sun.source.doctree.ParamTree;
import com.sun.source.doctree.StartElementTree;

/** Reads single facts off doc trees. */
final class DocFacts {
  private DocFacts() {}

  /** The kind of a doc tree. */
  /* default */ static DocTree.Kind kindOf(final DocTree tree) {
    return tree.getKind();
  }

  /** The name a param tag documents. */
  /* default */ static String nameOf(final ParamTree param) {
    return String.valueOf(param.getName().getName());
  }

  /** The name of an HTML entity tree. */
  /* default */ static String nameOf(final EntityTree tree) {
    return String.valueOf(tree.getName());
  }

  /** The name of an HTML start tag. */
  /* default */ static String nameOf(final StartElementTree tree) {
    return String.valueOf(tree.getName());
  }

  /** The name of an HTML end tag. */
  /* default */ static String nameOf(final EndElementTree tree) {
    return String.valueOf(tree.getName());
  }
}
