/** A position on the plane. */
export interface Point {
  /** The horizontal position. */
  readonly x: number;
  /** The vertical position. */
  readonly y: number;
}

/** The unit a length is measured in. */
export enum Unit {
  /** One millimeter. */
  Millimeter = "mm",
  /** One centimeter. */
  Centimeter = "cm",
}

/**
 * Multiplies a length.
 * @param length - The length to scale.
 * @param by - The factor.
 * @returns The scaled length.
 * @example
 * ```ts
 * scale(2, 3); // 6
 * ```
 */
export function scale(length: number, by: number): number;
/**
 * Moves a position away from the origin.
 * @param point - The position to scale.
 * @param by - The factor.
 * @returns The scaled position.
 */
export function scale(point: Point, by: number): Point;
export function scale(value: number | Point, by: number): number | Point {
  return typeof value === "number" ? value * by : { x: value.x * by, y: value.y * by };
}
