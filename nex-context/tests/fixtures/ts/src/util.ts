/** The largest depth. */
export const MAX_DEPTH = 8;

/**
 * Always the same number.
 */
export function helper(): number {
  return 2;
}

export function join(...parts: string[]): string {
  return parts.join("");
}

export type Pair = [number, number];
