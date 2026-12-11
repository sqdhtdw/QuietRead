import { invokeApi } from "./client";
import type { PurifyRule, PurifyRuleInput, PurifyTestResult, ReparseResult } from "@/types";

export function listPurifyRules(bookId: string | null = null): Promise<PurifyRule[]> {
  return invokeApi<PurifyRule[]>("list_purify_rules", { bookId });
}

export function savePurifyRule(input: PurifyRuleInput): Promise<PurifyRule> {
  return invokeApi<PurifyRule>("save_purify_rule", { input });
}

export function togglePurifyRule(ruleId: number, isEnabled: boolean): Promise<void> {
  return invokeApi<void>("toggle_purify_rule", { ruleId, isEnabled });
}

export function deletePurifyRule(ruleId: number): Promise<void> {
  return invokeApi<void>("delete_purify_rule", { ruleId });
}

export function testPurifyRule(
  pattern: string,
  replacement: string,
  isRegex: boolean,
  sampleText: string,
): Promise<PurifyTestResult> {
  return invokeApi<PurifyTestResult>("test_purify_rule", {
    pattern,
    replacement,
    isRegex,
    sampleText,
  });
}

export function applyPurifyRulesToBook(bookId: string): Promise<ReparseResult> {
  return invokeApi<ReparseResult>("apply_purify_rules_to_book", { bookId });
}
