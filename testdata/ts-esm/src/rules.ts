import type { RuleDefinition } from "./types.js";

function servesHttp(file: string): boolean {
  return file.endsWith(".ts");
}

export const RULES: RuleDefinition[] = [
  { id: "cors", appliesTo: servesHttp },
  { id: "timeouts", appliesTo: servesHttp },
  { id: "any-file", appliesTo: (file) => file.length > 0 },
];
