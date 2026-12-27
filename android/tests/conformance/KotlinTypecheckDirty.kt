package com.example.dxconformance

import android.os.Bundle

/** Reads a bundle. */
object KotlinTypecheckDirty {
    /** Returns the number of keys. */
    fun count(bundle: Bundle): Int = bundle.size().toInt()
}
