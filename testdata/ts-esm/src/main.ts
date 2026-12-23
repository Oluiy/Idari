import { writeFile } from "./util/fsWrite.js";
import { rustChecker } from "./checkers/rust.js";
import { nodeChecker } from "./checkers/node.js";
import { RULES } from "./rules.js";
import { saveProgress } from "./progress.js";
import type { Checker } from "./types.js";

const CHECKERS: Record<string, Checker> = { rust: rustChecker, node: nodeChecker };

// The registry: a checker missing from this list never runs.
export const ALL_CHECKERS: Checker[] = [rustChecker, nodeChecker];

export function main(lang: string): boolean {
  writeFile("report.txt", RULES.map((r) => r.id).join(","));
  saveProgress([lang]);
  return CHECKERS[lang].check(".");
}
