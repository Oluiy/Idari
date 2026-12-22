import { writeFile } from "./util/fsWrite.js";

// Writes to disk only through the helper: the effect must still show,
// attributed to `fsWrite.writeFile`.
export function saveProgress(done: string[]): void {
  writeFile("progress.json", JSON.stringify(done));
}
