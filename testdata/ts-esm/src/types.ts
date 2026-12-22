export interface Checker {
  name: string;
  check(dir: string): boolean;
}

export interface RuleDefinition {
  id: string;
  appliesTo: (file: string) => boolean;
}
