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
// The UI operations themselves (`set_favorite`, `tag_assets`, `undo`, …) are plan P3 Task 3.6's;
// `opMutation` and `opUndo` reach them by name through the client until `generated.ts` has them.

import { createSubscriber } from "svelte/reactivity";
import { ApiError, type Answer, type Client } from "../api/client";
import type { QueryCache, Tag } from "./query.svelte";

/** What every UI write answers (plan P3 Task 3.6: `{op_id?, changed, gen}`). */
export interface WriteResult {
  /** The op this write created — what undo targets. Absent when the write is not undoable. */
  op_id?: string | null;
  /** The catalog generation the write committed at. */
  gen?: number | null;
  changed?: unknown;
}

export interface MutationSpec<I, O extends WriteResult = WriteResult> {
  /** For messages and diagnostics. */
  name: string;
  /** The domains this write changes: their resources are invalidated after it. Required. */
  invalidates: readonly Tag[];
  /** Perform it once. */
  send(input: I, signal: AbortSignal): Promise<Answer<O>>;
}

export interface Outcome<O> {
  opId: string | null;
  gen: number | null;
  data: O;
}

/** How undo and redo reach the app. */
export interface UndoTransport {
  undo(opId: string, signal: AbortSignal): Promise<Answer<WriteResult>>;
  redo(opId: string, signal: AbortSignal): Promise<Answer<WriteResult>>;
}

/** A catalog operation as a mutation, called by name. */
export function opMutation<I extends object, O extends WriteResult = WriteResult>(client: Client, name: string, invalidates: readonly Tag[]): MutationSpec<I, O> {
  return {
    name,
    invalidates,
    send: (input, signal) => client.callByName(name, input as Readonly<Record<string, unknown>>, { signal }) as Promise<Answer<O>>,
  };
}

/** Undo and redo as the `undo` / `redo` operations, each taking `{op_id}`. */
export function opUndo(client: Client): UndoTransport {
  const send = (name: string) => (opId: string, signal: AbortSignal) => client.callByName(name, { op_id: opId }, { signal }) as Promise<Answer<WriteResult>>;
  return { undo: send("undo"), redo: send("redo") };
}

function asApiError(e: unknown): ApiError {
  if (e instanceof ApiError) return e;
  return new ApiError("internal", e instanceof Error ? e.message : String(e), 0, "client");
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
  #undo: string[] = [];
  #redo: string[] = [];
  #tags = new Map<string, readonly Tag[]>();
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
  get undoTarget(): string | null {
    this.#subscribe();
    return this.#undo.at(-1) ?? null;
  }

  /** The op `redo()` would send, or null (reactive). */
  get redoTarget(): string | null {
    this.#subscribe();
    return this.#redo.at(-1) ?? null;
  }

  /** Perform `spec` with `input`; resolves once the resources it invalidated have re-read. */
  async run<I, O extends WriteResult>(spec: MutationSpec<I, O>, input: I, options: { signal?: AbortSignal } = {}): Promise<Outcome<O>> {
    const answer = await this.#send(() => spec.send(input, options.signal ?? new AbortController().signal));
    const opId = answer.data?.op_id ?? null;
    const gen = answer.data?.gen ?? answer.gen ?? null;
    if (opId) {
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
  async undo(opId: string | null = this.#undo.at(-1) ?? null, options: { signal?: AbortSignal } = {}): Promise<Outcome<WriteResult> | null> {
    if (!opId) return null;
    const outcome = await this.#reverse(opId, (signal) => this.#transport.undo(opId, signal), options.signal);
    this.#move(opId, this.#undo, this.#redo);
    return outcome;
  }

  /** Redo op `opId` — by default the latest one undone here. */
  async redo(opId: string | null = this.#redo.at(-1) ?? null, options: { signal?: AbortSignal } = {}): Promise<Outcome<WriteResult> | null> {
    if (!opId) return null;
    const outcome = await this.#reverse(opId, (signal) => this.#transport.redo(opId, signal), options.signal);
    this.#move(opId, this.#redo, this.#undo);
    return outcome;
  }

  async #reverse(opId: string, send: (signal: AbortSignal) => Promise<Answer<WriteResult>>, signal?: AbortSignal): Promise<Outcome<WriteResult>> {
    const answer = await this.#send(() => send(signal ?? new AbortController().signal));
    const gen = answer.data?.gen ?? answer.gen ?? null;
    // An op made before this page loaded has no recorded tags: assume the catalog.
    await this.#cache.invalidate(this.#tags.get(opId) ?? ["catalog"], { gen });
    return { opId, gen, data: answer.data };
  }

  #move(opId: string, from: string[], to: string[]): void {
    const i = from.lastIndexOf(opId);
    if (i >= 0) from.splice(i, 1);
    to.push(opId);
    this.#changed();
  }

  async #send<O>(send: () => Promise<Answer<O>>): Promise<Answer<O>> {
    try {
      return await send();
    } catch (e) {
      const error = asApiError(e);
      if (error.policy === "toast" || error.policy === "blocking") this.#report(error);
      throw error;
    }
  }
}
