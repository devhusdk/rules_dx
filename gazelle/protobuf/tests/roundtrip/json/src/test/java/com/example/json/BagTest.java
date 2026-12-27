package com.example.json;

import static org.junit.Assert.assertEquals;

import com.example.json.v1.Annotations.Label;
import com.example.json.v1.BagOuterClass.Bag;
import org.junit.Test;

/** Uses classes generated from the source folder of the module. */
public final class BagTest {
  /** A message holds a message from a file imported by its path in the folder. */
  @Test
  public void holdsTheImportedMessage() {
    final Label label = Label.newBuilder().setText("fragile").build();
    final Bag bag = Bag.newBuilder().setLabel(label).build();
    assertEquals("fragile", bag.getLabel().getText());
  }
}
