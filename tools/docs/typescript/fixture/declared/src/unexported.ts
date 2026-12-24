interface Hidden {
  size: number;
}

/** Returns a type that the module does not export. */
export function reveal(): Hidden {
  return { size: 1 };
}
