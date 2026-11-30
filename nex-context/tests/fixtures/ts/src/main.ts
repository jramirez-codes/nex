import { Parser } from "./parser";
import { render } from "./view";
import * as path from "path";
const legacy = require("./legacy");

/** Parse and count. */
export function run(src: string): number {
  const p = new Parser(src);
  legacy.shout(src);
  render(src);
  path.join("a", "b");
  return p.parse().length;
}
