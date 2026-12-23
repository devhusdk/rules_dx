# Qt Translation Files

Verifies that Qt Linguist `.ts` files are not taken for TypeScript. `translations` holds nothing else, so it
needs no `tsconfig.json` and its build file stays as it is. `mixed` also holds a TypeScript source, and only that
source gets a `typescript_library`.
