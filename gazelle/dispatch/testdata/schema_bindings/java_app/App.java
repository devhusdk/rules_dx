package app;

import dx.avro.Color;
import dx.capnp.KindSchema;
import dx.fbs.Point;
import dx.thrift.Shape;

public final class App {
  public Shape shape;
  public Point point;
  public KindSchema kind;
  public Color color;
}
