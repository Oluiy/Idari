import { writeFileSync } from "node:fs";

export function writeFile(path: string, contents: string): void {
  writeFileSync(path, contents);
}

// Genuinely unused: the one function `map` should call possibly dead.
export function ensureDir(path: string): string {
  return path;
}
