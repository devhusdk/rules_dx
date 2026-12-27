package com.example.dxconformance;

import android.os.Bundle;

/** Reads a bundle. */
public final class TypecheckDirty {
  private TypecheckDirty() {}

  /** Returns the value of the key in capitals. */
  public static String value(final Bundle bundle, final String key) {
    return bundle.getString(key, "").toUpperCase();
  }
}
