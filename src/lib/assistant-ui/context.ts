// What a generated answer can do when the user clicks in it: open a Thunes
// page, or ask a follow-up question. Both are explicit user actions.
import { getContext, setContext } from "svelte";

export interface AnswerActions {
  /** Puts a follow-up question in the field and sends it (click = explicit request). */
  ask: (question: string) => void;
  /** Opens a Thunes page ("budget/operations"). */
  open: (page: string) => void;
}

const KEY = Symbol("assistant-answer");

export const setAnswerActions = (a: AnswerActions) => setContext(KEY, a);
export const answerActions = (): AnswerActions | undefined => getContext(KEY);
