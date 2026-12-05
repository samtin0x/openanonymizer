/** Options of `new Redactor(options)`; every field is optional. */
export interface RedactorOptions {
  /**
   * The largest input a call accepts, in UTF-8 bytes (default 10 MiB). A larger one throws an `Error` with
   * `code === "ERR_INPUT_TOO_LARGE"` before any work is done.
   */
  maxInputBytes?: number;
  /**
   * What a call does when a rule reaches its step limit and the scan of a text stops early: `"mask"` (default: the
   * whole text becomes `<UNSCANNED_n>`), `"refuse"` (throw an `Error` with `code === "ERR_INCOMPLETE_SCAN"`) or
   * `"report"` (return what was found). The JSON's `complete` is false in both of the latter non-throwing cases.
   */
  limitPolicy?: "mask" | "refuse" | "report";
  /**
   * A key that names each placeholder `<TYPE_hex>` instead of `<TYPE_n>`: the first `placeholderLength` hex digits of
   * HMAC-SHA256(key, type + "\x1f" + value), the same in every call and process that uses the key. A string is taken
   * as UTF-8; an empty key throws (code `InvalidArg`).
   */
  placeholderKey?: string | Uint8Array;
  /** The number of hex digits of a keyed placeholder: an integer from 8 to 16 (default 12). */
  placeholderLength?: number;
  /**
   * `"fast"` (default) runs the rules alone. `"full"` also runs the judge model on the shapes the rules left
   * uncovered (digit runs, letter-and-digit codes, street names), masks those it scores at 0.70 or more (reason
   * `"model"`), and runs its name tagger (`namesModel`). The former names `"precise"`, `"strict"` and `"balanced"`
   * throw. Without a usable judge model the constructor throws an `Error` with `code === "ERR_JUDGE_MODEL"`, when the
   * published model cannot be downloaded `code === "ERR_MODEL_DOWNLOAD"`; a model that fails on a text throws
   * `code === "ERR_JUDGE"`.
   */
  mode?: "fast" | "full";
  /**
   * The judge model directory (`tokenizer.json` and `model_int8.onnx`); default: the `OPENANONYMIZER_JUDGE_DIR`
   * environment variable, else the published model in the local cache, which the constructor downloads (about
   * 350 MB, once, blocking) when it is not there: call `downloadModel()` first to fetch it without blocking. It loads
   * on the first text that needs it.
   */
  judgeModel?: string;
  /** The threads the judge model runs on: a positive integer (default: the cores, at most 8). */
  judgeThreads?: number;
  /**
   * The ONNX Runtime library the judge model runs on: a path to Microsoft's `libonnxruntime.so`,
   * `libonnxruntime.dylib` or `onnxruntime.dll`. Default: the `ORT_DYLIB_PATH` environment variable, else the library
   * of the installed `onnxruntime-node` package (an optional dependency), else the one in the model directory; without
   * any, a full-mode `Redactor` throws `code === "ERR_JUDGE_MODEL"`. The first judge model of a process to
   * load picks the library for the whole process. Fast mode never looks for it.
   */
  onnxruntime?: string;
  /**
   * Detect people's names (`PERSON`) from labelled fields, letters, chat speakers, e-mail display names and running
   * text (default true).
   */
  names?: boolean;
  /**
   * Whether full mode runs the judge model's name tagger, which finds people's names in running
   * text (a person's given and family names come back as `parts`): `"auto"` (default: whenever the model has one;
   * a model without one runs the judge alone), `"off"` (names and organisations from the rules alone), `"always"`
   * (throws `code === "ERR_JUDGE"` without one).
   */
  namesModel?: 'auto' | 'always' | 'off';
  /**
   * Detect quasi-identifiers (`QUASI_*`: age, gender, nationality, occupation, place) in labelled fields of a text
   * that names a person (default false).
   */
  quasi?: boolean;
  /**
   * Detect special categories (`SPECIAL_*`: health, religion, ethnicity, criminal record, politics, biometrics) in
   * labelled fields of a text that names a person (default false).
   */
  special?: boolean;
  /**
   * What a match is replaced by: `"placeholder"` (numbered, the default), `"keyed"` (the default with a
   * `placeholderKey`; throws `InvalidArg` without one) or `"surrogate"`: a fake value of the same type, country and
   * layout for phones, IBANs, cards, checksummed person IDs, e-mails, profile URLs, IP and MAC addresses, IMEIs and
   * secrets, the year for a date of birth and a ten-year band for an age (both 90+ top-coded), a placeholder for
   * every other type. With a `placeholderKey` the same value gets the same surrogate in every call; without, the key
   * is random per call. The output stays pseudonymised data while the key or the mapping exists.
   */
  replace?: "placeholder" | "keyed" | "surrogate";
  /**
   * `"invalid"` (default): surrogates keep the layout but are deliberately invalid (wrong check digits, numbers
   * outside the plan or NANP 555-01xx, documentation IPs, `.example` domains). `"valid"`: valid values, which may
   * be a real person's. The former names `"strict"` (now `"invalid"`) and `"utility"` (now `"valid"`) throw.
   */
  surrogateProfile?: "invalid" | "valid";
}

/** The result of `redactRelease`. */
export interface Release {
  /** The JSON result without the original values; offsets point into the redacted text. */
  release: string;
  /** The JSON mapping from each replacement to its original value: store it apart, under the key's custody. */
  mapping: string;
}

/**
 * An immutable redactor; one instance can serve every request. An internal engine error throws an `Error` with
 * `code === "ERR_INTERNAL"` and a fixed message.
 */
export class Redactor {
  constructor(options?: RedactorOptions);
  /** The largest input a call accepts, in UTF-8 bytes. */
  readonly maxInputBytes: number;
  /** The mode. */
  readonly mode: "fast" | "full";
  /** Whether placeholders are keyed (`<TYPE_hex>`, with a `placeholderKey`) rather than numbered. */
  readonly keyedPlaceholders: boolean;
  /** What a match is replaced by. */
  readonly replace: "placeholder" | "keyed" | "surrogate";
  /** The surrogate profile. */
  readonly surrogateProfile: "invalid" | "valid";
  /**
   * `{"text": redacted, "matches": [...], "complete": bool}`: code-point and UTF-8 byte offsets (JS strings index
   * UTF-16); `complete` is false when a scan stopped early at a rule's step limit.
   */
  redactTextJson(text: string): string;
  /**
   * Redact a chat request, a JSON array of `{"role", "content"}` messages (string content or content parts), with
   * one placeholder mapping, finding values split across two consecutive user messages. Returns
   * `{"messages", "findings", "placeholders", "texts", "complete"}` (`complete` as for `redactTextJson`); throws
   * (code `InvalidArg`) when the request is not a JSON array of message objects.
   */
  redactMessagesJson(request: string): string;
  /** Many texts on all cores in one (blocking) call; the first text the engine refuses throws for the batch. */
  redactBatchJson(texts: string[]): string[];
  /**
   * The values-free JSON result of `text` (offsets into the redacted text) and, apart from it, the JSON mapping from
   * each replacement to its original value (byte-identical across all bindings).
   */
  redactRelease(text: string): Release;
  /**
   * The values-free run manifest of `results`, JSON results of this redactor: options, key fingerprint, per-type
   * counts and what the replacements keep. Throws (code `InvalidArg`) for a string that is not such a result.
   */
  manifest(results: string[]): string;
  /** Compile the pattern tables now instead of on first use. */
  warmUp(): void;
}

/**
 * Download the published judge model of full mode into the cache, unless the cache already holds
 * it (checked by SHA-256), on a worker thread. Resolves to the model directory, `<root>/judge/<revision>/`, where
 * `<root>` is `cacheDir`, else `OPENANONYMIZER_CACHE_DIR`, else `openanonymizer` in the platform's cache directory.
 * Rejects with an `Error` whose `code` is `"ERR_MODEL_DOWNLOAD"` when a download fails or a file does not match its
 * published SHA-256 (the file is deleted), and `"ERR_JUDGE_MODEL"` offline (`OPENANONYMIZER_OFFLINE=1`) without the
 * model in the cache.
 */
export function downloadModel(cacheDir?: string): Promise<string>;

/** The engine version. */
export function version(): string;
