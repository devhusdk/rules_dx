# Qt kinds from Qt includes

Verifies that a library or test whose source has a system include starting with
a `Qt` module directory, such as `<QtCore/QString>`, is generated as
`qt_cc_library` or `qt_cc_test` loaded from `@rules_dx//qt:defs.bzl`.

The `qt` directory gets the Qt kinds and the `plain` directory keeps `cc_library`
and `cc_test`. The `rerun` directory already holds the generated Qt rules and
stays unchanged.

The `flip` directory holds `cc_library` and `cc_test` over Qt sources and ends with
only `qt_cc_library` and `qt_cc_test`.

The `modules` directory includes `<QtWidgets/QWidget>` and holds a `Q_OBJECT` header,
so the library gets `modules = ["core", "widgets"]` and the header moves to `moc_hdrs`.

The `moc` directory starts with a `Q_OBJECT` header in `hdrs`, a removed header in
`moc_hdrs` and a module no include names. The header moves, the removed one goes and
the extra module stays. The `user` directory includes that header and gets the library
in `deps`.

The `window` directory holds a handwritten `qt_cc_binary` that owns its `moc_hdrs`, so
no library is generated.
