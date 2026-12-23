import type { Point } from "./units";

/** A closed two-dimensional figure. */
export interface Shape {
  /** Where the figure is centered. */
  readonly center: Point;
  /** Returns the enclosed area. */
  readonly area: () => number;
}

/** A circle around a center point. */
export class Circle implements Shape {
  /** Where the circle is centered. */
  readonly center: Point;
  /** The distance from the middle to the edge. */
  readonly radius: number;

  /**
   * Creates a circle.
   * @param center - The middle of the circle.
   * @param radius - The distance from the middle to the edge.
   */
  constructor(center: Point, radius: number) {
    this.center = center;
    this.radius = radius;
  }

  /** Returns the enclosed area. */
  area(): number {
    return Math.PI * this.squaredRadius();
  }

  /** Returns a copy with the radius multiplied by `factor`. */
  grow(factor = 2): Circle {
    return new Circle(this.center, this.radius * factor);
  }

  /** @internal */
  debugName(): string {
    return `circle of radius ${this.radius}`;
  }

  private squaredRadius(): number {
    return this.radius ** 2;
  }
}
