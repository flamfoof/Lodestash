// Mutations: every write the UI makes, and undo/redo (spec §9.2 rule 2; plan P6 Task 6.7).
//
// - **A mutation declares what it invalidates.** `invalidates` is required, so a write cannot
//   forget to refresh what it changed (review R2: eight hand-written `write()`s, each forgetting a
//   different refresh). After the write, those resources are invalidated with the generation the
//   write committed at, and `run` resolves only once the ones on screen have re-read — the writer
//   never sees its own change undone on screen (review U3).
// - **A write returns the op id it created; undo and redo send that id.** `undo()` with no argument
//   undoes *this person's* latest write — the top of a stack of op ids their own writes returned —
//   never "the newest op in the log", which may be an agent's (review U4).
// - **Errors.** A failure is an `ApiError`, thrown to the caller; one whose policy is a toast or the
//   blocking screen is also reported to the cache's sink, so a caller handles only `inline` ones.
//
// The UI operations themselves (`set_favorite`, `tag_assets`, `undo`, …) are the operation
// catalog's (plan P3 Task 3.6); `opMutation` and `opUndo` call them with their generated types.

import { createSubscriber } from "svelte/reactivity";
import { ApiError, type Answer, type Client } from "../api/client";
import type { OperationName, OpInput, OpOutput, WriteAnswer } from "../api/generated";
import type { QueryCache, Tag } from "./query.svelte";

/** An undo-log row's id (`WriteAnswer.op_id`): an integer. */
export type OpId = number;

/**
 * What a write answers, as far as this layer reads it: `WriteAnswer`'s op and generation. A write
 * that answers something else (`update_project` answers the project) simply carries neither — it
 * is not undoable, and what it invalidated is re-read without a floor.
 */
export type WriteResult = Partial<Pick<WriteAnswer, "op_id" | "gen">>;

const written = (data: unknown): WriteResult => (data !== null && typeof data === "object" ? (data as WriteResult) : {});

export interface MutationSpec<I, O = WriteAnswer> {
  /** For messages and diagnostics. */
  name: string;
  /** The domains this write changes: their resources are invalidated after it. Required. */
  invalidates: readonly Tag[];
  /** Perform it once. */
  send(input: I, signal: AbortSignal): Promise<Answer<O>>;
}

export interface Outcome<O> {
  opId: OpId | null;
  gen: number | null;
  data: O;
}

/** How undo and redo reach the app. */
export interface UndoTransport {
  undo(opId: OpId, signal: AbortSignal): Promise<Answer<WriteResult>>;
  redo(opId: OpId, signal: AbortSignal): Promise<Answer<WriteResult>>;
}

/** A catalog operation as a mutation, with the catalog's input and answer types. */
export function opMutation<N extends OperationName>(client: Client, name: N, invalidates: readonly Tag[]): MutationSpec<OpInput<N>, OpOutput<N>> {
  return {
    name,
    invalidates,
    send: (input, signal) => client.call(name, input, { signal }),
  };
}

/** Undo and redo as the `undo` / `redo` operations, each taking `{op_id}`. */
export function opUndo(client: Client): UndoTransport {
  return {
    undo: (op_id, signal) => client.call("undo", { op_id }, { signal }),
    redo: (op_id, signal) => client.call("redo", { op_id }, { signal }),
  };
}

function asApiError(e: unknown): ApiError {
  if (e instanceof ApiError) return e;
  return new ApiError("internal", e instanceof Error ? e.message : String(e), 0, "client");
}

export interface RunOptions {
  signal?: AbortSignal;
  /**
   * Error codes this call shows beside the control that sent it (a taken name under its field).
   * Such a failure is still thrown, but is not also reported to the sink — the global policy for
   * the code is unchanged; this one call site has said it handles it.
   */
  inline?: readonly string[];
}

export interface MutationsOptions {
  /** Where toast and blocking failures go — the same sink as the cache's. */
  report?(error: ApiError): void;
}

export class Mutations {
  #cache: QueryCache;
  #transport: UndoTransport;
  #report: (e: ApiError) => void;
  /** This person's undoable writes, oldest first, and what each invalidated. */
  #undo: OpId[] = [];
  #redo: OpId[] = [];
  #tags = new Map<OpId, readonly Tag[]>();
  #subscribe: () => void;
  #changed: () => void = () => {};

  constructor(cache: QueryCache, transport: UndoTransport, options: MutationsOptions = {}) {
    this.#cache = cache;
    this.#transport = transport;
    this.#report = (e) => options.report?.(e);
    this.#subscribe = createSubscriber((update) => {
      this.#changed = update;
      return () => {
        this.#changed = () => {};
      };
    });
  }

  /** The op `undo()` would send, or null (reactive). */
  get undoTarget(): OpId | null {
    this.#subscribe();
    return this.#undo.at(-1) ?? null;
  }

  /** The op `redo()` would send, or null (reactive). */
  get redoTarget(): OpId | null {
    this.#subscribe();
    return this.#redo.at(-1) ?? null;
  }

  /** Perform `spec` with `input`; resolves once the resources it invalidated have re-read. */
  async run<I, O>(spec: MutationSpec<I, O>, input: I, options: RunOptions = {}): Promise<Outcome<O>> {
    const answer = await this.#send(() => spec.send(input, options.signal ?? new AbortController().signal), options.inline);
    const opId = written(answer.data).op_id ?? null;
    const gen = written(answer.data).gen ?? answer.gen ?? null;
    if (opId !== null) {
      this.#undo.push(opId);
      this.#redo = [];
      this.#tags.set(opId, spec.invalidates);
      this.#changed();
    }
    await this.#cache.invalidate(spec.invalidates, { gen });
    return { opId, gen, data: answer.data };
  }

  /**
   * Undo op `opId` — by default this person's latest undoable write. Sends that id; never asks the
   * app to undo "the newest". Resolves to null when there is nothing to undo.
   */
  async undo(opId: OpId | null = this.#undo.at(-1) ?? null, options: { signal?: AbortSignal } = {}): Promise<Outcome<WriteResult> | null> {
    if (opId === null) return null;
    const outcome = await this.#reverse(opId, (signal) => this.#transport.undo(opId, signal), options.signal);
    this.#move(opId, this.#undo, this.#redo);
    return outcome;
  }

  /** Redo op `opId` — by default the latest one undone here. */
  async redo(opId: OpId | null = this.#redo.at(-1) ?? null, options: { signal?: AbortSignal } = {}): Promise<Outcome<WriteResult> | null> {
    if (opId === null) return null;
    const outcome = await this.#reverse(opId, (signal) => this.#transport.redo(opId, signal), options.signal);
    this.#move(opId, this.#redo, this.#undo);
    return outcome;
  }

  async #reverse(opId: OpId, send: (signal: AbortSignal) => Promise<Answer<WriteResult>>, signal?: AbortSignal): Promise<Outcome<WriteResult>> {
    const answer = await this.#send(() => send(signal ?? new AbortController().signal));
    const gen = written(answer.data).gen ?? answer.gen ?? null;
    // An op made before this page loaded has no recorded tags: assume the catalog.
    await this.#cache.invalidate(this.#tags.get(opId) ?? ["catalog"], { gen });
    return { opId, gen, data: answer.data };
  }

  #move(opId: OpId, from: OpId[], to: OpId[]): void {
    const i = from.lastIndexOf(opId);
    if (i >= 0) from.splice(i, 1);
    to.push(opId);
    this.#changed();
  }

  async #send<O>(send: () => Promise<Answer<O>>, inline: readonly string[] = []): Promise<Answer<O>> {
    try {
      return await send();
    } catch (e) {
      const error = asApiError(e);
      // The caller has a place for this refusal: it is thrown to it and said there, once.
      if (!inline.includes(error.code) && (error.policy === "toast" || error.policy === "blocking")) this.#report(error);
      throw error;
    }
  }
}
