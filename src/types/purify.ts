export type PurifyScope = "global" | "book";

export interface PurifyRule {
  id: number;
  name: string;
  pattern: string;
  replacement: string;
  isRegex: boolean;
  isEnabled: boolean;
  scope: PurifyScope;
  bookId: string | null;
  priority: number;
  isBuiltin: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface PurifyRuleInput {
  id?: number | null;
  name: string;
  pattern: string;
  replacement?: string;
  isRegex?: boolean;
  isEnabled?: boolean;
  scope?: PurifyScope;
  bookId?: string | null;
  priority?: number;
}

export interface PurifyTestResult {
  output: string;
  matchCount: number;
}
