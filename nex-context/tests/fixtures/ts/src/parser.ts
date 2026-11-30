import { helper, MAX_DEPTH as LIMIT } from "./util";
import * as util from "./util";

/** Something that greets. */
export interface Greeter {
  greet(): string;
}

/** Splits text into words. */
export class Parser implements Greeter {
  constructor(private src: string) {}

  /** Split into tokens. */
  parse(): string[] {
    const limit = helper() + util.helper() + LIMIT;
    return this.src.split(" ").slice(0, limit).map((w) => this.nextToken(w));
  }

  private nextToken(word: string): string {
    return word;
  }

  greet(): string {
    return `hi ${this.src}`;
  }
}
