package com.acme.a;

import com.acme.b.ShapesKt;

public final class Plain {
  public static void main(String[] args) {
    System.out.println(ShapesKt.area(new Plain()));
  }
}
