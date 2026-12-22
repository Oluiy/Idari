import type { Checker } from "../types.js";

export const nodeChecker: Checker = {
  name: "node",
  check: (dir) => {
    const stdout = dir.trim();
    return stdout.length > 0;
  },
};
