// Calculations in a note (ADR 0047): a line that ends with `=` and holds a sum before it gets its
// result, e.g. `Rent: 3 * 450 =`. Pure, with its own small parser (never `eval`) and exact
// rational arithmetic on BigInt, so 0.1 + 0.2 is 0.3.
//
// When in doubt the answer is `null` and nothing is shown: text glued to the sum, a date, a number
// like `1.234` whose meaning nothing in the sum settles, mixed currencies, a division by zero.

export type Decimal = "." | ",";

export interface LineCalculation {
  /** Where the `=` stands in the line. */
  equals: number;
  /** The result as it is written after the `=`. */
  result: string;
}

/** Longer lines are not looked at. */
const MAX_LINE = 1000;
/** Longest sum, in characters. */
const MAX_SUM = 200;
/** Longest number, in digits. */
const MAX_DIGITS = 30;
/** Deepest nesting of brackets and signs. */
const MAX_DEPTH = 20;
const MAX_EXPONENT = 100n;
/** Larger numerators or denominators end the calculation. */
const MAX_BITS = 400;
/** Decimals shown of a quotient that does not end. */
const MAX_DECIMALS = 10;
/** Decimals of money. */
const MONEY_DECIMALS = 2;

const CURRENCY_WORDS = new Set(["EUR", "USD", "CHF", "GBP", "JPY", "PLN", "TRY", "RUB", "CNY"]);

type Kind = "space" | "number" | "op" | "open" | "close" | "percent" | "money" | "other";

interface Token {
  kind: Kind;
  text: string;
  at: number;
}

const TOKEN =
  /(\s+)|(\d+(?:[.,'\u2019\u00A0\u202F]\d+)*)|([-+*/^\u00D7\u00F7\u00B7\u22C5\u2212\u2215])|(\()|(\))|(%)|([\u20AC$\u00A3\u00A5\u20B9\u20BA\u20BD]|z\u0142(?!\p{L}))|(\p{L}+)|([\s\S])/gu;

function tokens(body: string): Token[] {
  const list: Token[] = [];
  const kinds: Kind[] = [
    "space",
    "number",
    "op",
    "open",
    "close",
    "percent",
    "money",
    "other",
    "other",
  ];
  for (const match of body.matchAll(TOKEN)) {
    const group = match.slice(1).findIndex((part: string | undefined) => part !== undefined);
    const text = match[0];
    let kind = kinds[group] ?? "other";
    if (kind === "other" && CURRENCY_WORDS.has(text)) kind = "money";
    list.push({ kind, text, at: match.index });
  }
  return list;
}

/** Quote marks, a heading mark, a list marker and a task box are no part of the sum. */
const LINE_PREFIX = /^\s*(?:>\s*)*(?:#{1,6}\s+)?(?:(?:[-*+]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s+)?)?/;

/** Three numbers joined without a space by `-` or `/`: a date or an ID, not a sum. */
const DATE_LIKE = /\d+([-/])\d+\1\d+/;

/**
 * Signs that are an operator only between two operands and text elsewhere: a bullet at the start,
 * a dash after a label. `:` and the dashes a text program puts in (U+2013, U+2014) must also stand
 * apart from both, so a time like `10:30` stays text.
 */
const BETWEEN = /^[\u2022\u2219\u2715]$/;
const BETWEEN_SPACED = /^[:\u2013\u2014]$/;

function operatorsBetween(all: Token[]): void {
  all.forEach((token, index) => {
    if (token.kind !== "other") return;
    const apart = all[index - 1]?.kind === "space" && all[index + 1]?.kind === "space";
    if (!BETWEEN.test(token.text) && !(apart && BETWEEN_SPACED.test(token.text))) return;
    const left = all[index - 1]?.kind === "space" ? all[index - 2] : all[index - 1];
    const right = all[index + 1]?.kind === "space" ? all[index + 2] : all[index + 1];
    if (left === undefined || right === undefined) return;
    const after = left.kind === "number" || left.kind === "close" || left.kind === "percent";
    const before = right.kind === "number" || right.kind === "open" || right.kind === "money";
    if ((after || left.kind === "money") && before) token.kind = "op";
  });
}

/**
 * A number or `%` in the dropped part with nothing but a sign or up to two words between it and
 * the sum, as in `3 times 4 + 1`: the line means more than its tail, so the tail gets no result.
 */
const CUT_SUM = /[\d%](?:[^\p{L}\d]+(?:\p{L}+[^\p{L}\d]*){0,2})?$/u;
/** Not counted among those words: `5 EUR divided by 4`. */
const CURRENCY_IN_TEXT = /(?<!\p{L})(?:EUR|USD|CHF|GBP|JPY|PLN|TRY|RUB|CNY|z\u0142)(?!\p{L})/gu;
/**
 * The root words of the app's languages, whole words only (`Wurzelbehandlung` is none); Japanese
 * and Chinese write no spaces, so theirs need no word end.
 */
const ROOT_WORDS = [
  "sqrt|root|wurzel|quadratwurzel|ra\u00edz|raiz|racine|radice|pierwiastek|karek\u00f6k|k\u00f6k",
  "\u03c1\u03af\u03b6\u03b1|\u043a\u043e\u0440\u0435\u043d\u044c",
].join("|");
/** A root before the sum, also with up to two words between (`ra\u00edz cuadrada de 9`). */
const ROOT = new RegExp(
  `(?:[\\u221A-\\u221C]|(?<!\\p{L})(?:${ROOT_WORDS})(?!\\p{L})|\\u30eb\\u30fc\\u30c8|\\u5e73\\u65b9\\u6839|\\u6839\\u53f7)` +
    `[^\\p{L}\\d]*(?:\\p{L}+[^\\p{L}\\d]*){0,2}$`,
  "iu",
);
/** A function name right before the sum; `Max: 3 + 4` is a label. */
const FUNCTION_NAME = /(?<!\p{L})(?:sin|cos|tan|log|ln|exp|abs|min|max|sum|round)\s*$/iu;

/**
 * Signs that also separate a label: after `Invoice 12` they count nothing. They are refused as
 * the first operator when a word without a colon stands right before the sum.
 */
const SEPARATOR_SIGNS = /^[:\u2013\u2014\u2212\u2022\u2219\u2715\u22C5\u00B7]$/;
const WORD_WITHOUT_COLON = /\p{L}[^\p{L}\d:]*$/u;
/** `*` glued to a word or its colon sets a label bold or italic and multiplies nothing. */
const EMPHASIS = /(?<=[\p{L}:])\*+|\*+(?=\p{L})/gu;

/** The tokens of the sum at the end of `body`, without spaces; `null` when there is none. */
function sumTokens(body: string): { list: Token[]; spaced: Set<Token> } | null {
  const all = tokens(body);
  operatorsBetween(all);
  let start = 0;
  let open = 0;
  all.forEach((token, index) => {
    if (token.kind === "open") open += 1;
    // A `)` that closes nothing ends a remark: `Rent (warm) 3 * 450`.
    const stray = token.kind === "close" && open === 0;
    if (token.kind === "close" && !stray) open -= 1;
    if (token.kind === "other" || stray) start = index + 1;
    if (token.kind === "other") open = 0;
  });
  while (all[start]?.kind === "space") start += 1;
  const run = all.slice(start);
  const first = run[0];
  if (first === undefined) return null;
  const before = body.slice(0, first.at);
  if (before !== "") {
    // Glued to a word or a sign (`A4 + 2`, `.5 + 1`), or the minutes of a time (`10:00 - 2`).
    if (!/[\s:]$/.test(before) || /\d:$/.test(before)) return null;
    // `3 x 4 + 1`: the `x` was meant to multiply.
    if (/[\d)]\s*[xX]\s*$/.test(before)) return null;
    // `Rent - 3 * 450`: a dash after text separates, it is no minus.
    if (/^[-+\u2212]$/.test(first.text) && run[1]?.kind === "space") return null;
    if (CUT_SUM.test(before.replace(CURRENCY_IN_TEXT, ""))) return null;
    if (ROOT.test(before) || FUNCTION_NAME.test(before)) return null;
  }
  if (body.length - first.at > MAX_SUM || DATE_LIKE.test(body.slice(first.at))) return null;
  const spaced = new Set<Token>();
  const list: Token[] = [];
  let space = false;
  for (const token of run) {
    if (token.kind === "space") {
      space = true;
      continue;
    }
    if (space) spaced.add(token);
    space = false;
    list.push(token);
  }
  const sign = list.find((token) => token.kind === "op")?.text ?? "";
  if (SEPARATOR_SIGNS.test(sign) && WORD_WITHOUT_COLON.test(before)) return null;
  return { list, spaced };
}

// ---- Numbers ----------------------------------------------------------------------------------

interface Chunk {
  parts: string[];
  separators: string[];
  decimal: Decimal | null;
  group: string | null;
  /** A single `.` or `,` before exactly three digits, which may group or be the decimal sign. */
  open: string | null;
}

const otherSign = (sign: string): Decimal => (sign === "." ? "," : ".");

function isDecimal(sign: string | undefined): sign is Decimal {
  return sign === "." || sign === ",";
}

/** Whether the first `count` separators group the digits properly in threes. */
function grouped(parts: string[], count: number): boolean {
  const head = parts[0] ?? "";
  if (head.length > 3 || head.startsWith("0")) return false;
  return parts.slice(1, count + 1).every((part) => part.length === 3);
}

/** What a number as written tells about the sum's format; `null` when it is none. */
function readChunk(text: string): Chunk | null {
  const pieces = text.split(/([.,'\u2019\u00A0\u202F])/);
  const parts = pieces.filter((_, index) => index % 2 === 0);
  const separators = pieces.filter((_, index) => index % 2 === 1);
  if (parts.join("").length > MAX_DIGITS) return null;
  const chunk: Chunk = { parts, separators, decimal: null, group: null, open: null };
  const last = separators.at(-1);
  if (last === undefined) return chunk;
  const lead = separators.slice(0, -1);
  if (separators.length === 1 && isDecimal(last)) {
    const [head = "", tail = ""] = parts;
    if (tail.length === 3 && head.length <= 3 && !head.startsWith("0")) chunk.open = last;
    else chunk.decimal = last;
    return chunk;
  }
  const allSame = separators.every((sign) => sign === last);
  if (allSame) {
    if (!grouped(parts, separators.length)) return null;
    chunk.group = last;
    if (isDecimal(last)) chunk.decimal = otherSign(last);
    return chunk;
  }
  // Groups first, then one decimal sign.
  const group = lead[0];
  if (group === undefined || !isDecimal(last) || !lead.every((sign) => sign === group)) return null;
  if (!grouped(parts, lead.length)) return null;
  chunk.group = group;
  chunk.decimal = last;
  return chunk;
}

interface Format {
  decimal: Decimal | null;
  group: string | null;
}

/** The one format all numbers of the sum share; `null` when they disagree or leave doubt. */
function formatOf(chunks: Chunk[]): Format | null {
  const decimals = new Set(chunks.flatMap((chunk) => chunk.decimal ?? []));
  const groups = new Set(chunks.flatMap((chunk) => chunk.group ?? []));
  if (decimals.size > 1 || groups.size > 1) return null;
  let decimal = [...decimals][0] ?? null;
  let group = [...groups][0] ?? null;
  for (const chunk of chunks) {
    const sign = chunk.open;
    if (sign === null || sign === decimal) continue;
    // `1.234` alone: nothing says whether that is a thousand or one and a bit.
    if (decimal === null && group !== sign) return null;
    if (group !== null && group !== sign) return null;
    group = sign;
    decimal ??= otherSign(sign);
  }
  return decimal !== null && decimal === group ? null : { decimal, group };
}

function decimalsOf(chunk: Chunk, format: Format): number {
  const last = chunk.separators.at(-1);
  return last !== undefined && last === format.decimal ? (chunk.parts.at(-1)?.length ?? 0) : 0;
}

// ---- Exact arithmetic -------------------------------------------------------------------------

interface Value {
  /** Numerator and denominator, reduced; the denominator is positive. */
  n: bigint;
  d: bigint;
  money: boolean;
  /** Written with `%` (already divided by 100) and nothing but added to another percent since. */
  percent: boolean;
}

/** Ends the calculation: the sum is shown no result. */
class NoResult extends Error {}

function fail(): never {
  throw new NoResult();
}

const abs = (x: bigint) => (x < 0n ? -x : x);

function reduced(n: bigint, d: bigint, money: boolean, percent = false): Value {
  if (d === 0n) fail();
  let a = abs(n);
  let b = abs(d);
  while (b !== 0n) [a, b] = [b, a % b];
  const sign = d < 0n ? -1n : 1n;
  const next = { n: (sign * n) / a, d: (sign * d) / a, money, percent };
  if (abs(next.n).toString(2).length > MAX_BITS || next.d.toString(2).length > MAX_BITS) fail();
  return next;
}

/** `left + right` or `left - right`; a bare percent counts of what stands left of it. */
function add(left: Value, right: Value, sign: 1n | -1n): Value {
  if (right.percent && !left.percent) {
    return reduced(left.n * (right.d + sign * right.n), left.d * right.d, left.money);
  }
  // `19 % + 5` could mean several things.
  if (left.percent && !right.percent) fail();
  return reduced(
    left.n * right.d + sign * right.n * left.d,
    left.d * right.d,
    left.money || right.money,
    left.percent,
  );
}

function multiply(left: Value, right: Value): Value {
  if (left.money && right.money) fail();
  return reduced(left.n * right.n, left.d * right.d, left.money || right.money);
}

function divide(left: Value, right: Value): Value {
  if (right.money && !left.money) fail();
  // Money over money is a plain number.
  return reduced(left.n * right.d, left.d * right.n, left.money && !right.money);
}

function power(base: Value, exponent: Value): Value {
  if (base.money || exponent.money || exponent.d !== 1n || abs(exponent.n) > MAX_EXPONENT) fail();
  const times = abs(exponent.n);
  const bits = Math.max(abs(base.n).toString(2).length, base.d.toString(2).length) - 1;
  if (bits * Number(times) > MAX_BITS) fail();
  const n = base.n ** times;
  const d = base.d ** times;
  return exponent.n < 0n ? reduced(d, n, false) : reduced(n, d, false);
}

// ---- Parser -----------------------------------------------------------------------------------

interface Money {
  sign: string;
  before: boolean;
  spaced: boolean;
}

interface Parsed {
  value: Value;
  money: Money | null;
  /** Whether the first `%` stands apart from its number. */
  percentSpaced: boolean | null;
}

function parse(list: Token[], spaced: Set<Token>, values: Map<Token, Value>): Parsed {
  let at = 0;
  let depth = 0;
  let operators = 0;
  let money: Money | null = null;
  let percentSpaced: boolean | null = null;

  const peek = () => list[at];
  const take = (): Token => list[at++] ?? fail();
  const isOp = (signs: string) => {
    const token = peek();
    return token?.kind === "op" && signs.includes(token.text);
  };
  const currency = (sign: Token, before: boolean, space: boolean) => {
    if (money !== null && money.sign !== sign.text) fail();
    money ??= { sign: sign.text, before, spaced: space };
  };

  const expression = (): Value => {
    let value = term();
    while (isOp("+-\u2212\u2013\u2014")) {
      const sign = take().text === "+" ? 1n : -1n;
      operators += 1;
      value = add(value, term(), sign);
    }
    return value;
  };
  const term = (): Value => {
    let value = unary();
    while (isOp("*/:\u00D7\u00F7\u00B7\u22C5\u2022\u2219\u2715\u2215")) {
      const sign = take().text;
      operators += 1;
      value = "/:\u00F7\u2215".includes(sign) ? divide(value, unary()) : multiply(value, unary());
    }
    return value;
  };
  const unary = (): Value => {
    if (!isOp("+-\u2212")) return exponent();
    depth += 1;
    if (depth > MAX_DEPTH) fail();
    const minus = take().text !== "+";
    const value = unary();
    depth -= 1;
    return minus ? { ...value, n: -value.n } : value;
  };
  const exponent = (): Value => {
    const value = percentage();
    if (!isOp("^")) return value;
    take();
    operators += 1;
    depth += 1;
    if (depth > MAX_DEPTH) fail();
    const raised = power(value, unary());
    depth -= 1;
    return raised;
  };
  const percentage = (): Value => {
    const value = primary();
    const token = peek();
    if (token?.kind !== "percent") return value;
    take();
    if (value.money) fail();
    percentSpaced ??= spaced.has(token);
    return reduced(value.n, value.d * 100n, false, true);
  };
  const primary = (): Value => {
    let token = take();
    let marked = false;
    if (token.kind === "money") {
      const sign = token;
      token = take();
      currency(sign, true, spaced.has(token));
      marked = true;
    }
    let value: Value;
    if (token.kind === "number") {
      value = values.get(token) ?? fail();
    } else if (token.kind === "open") {
      depth += 1;
      if (depth > MAX_DEPTH) fail();
      value = expression();
      if (take().kind !== "close") fail();
      depth -= 1;
    } else {
      fail();
    }
    const after = peek();
    if (after?.kind === "money") {
      if (marked) fail();
      take();
      currency(after, false, spaced.has(after));
      marked = true;
    }
    return marked ? { ...value, money: true } : value;
  };

  const value = expression();
  // A number alone is no sum.
  if (at !== list.length || operators === 0) fail();
  return { value, money, percentSpaced };
}

// ---- Result -----------------------------------------------------------------------------------

/** The value rounded half away from zero to `places`, as digits before and after the point. */
function digits(value: Value, places: number) {
  const scale = 10n ** BigInt(places);
  const scaled = (abs(value.n) * scale * 2n + value.d) / (2n * value.d);
  return {
    zero: scaled === 0n,
    whole: (scaled / scale).toString(),
    part: places === 0 ? "" : (scaled % scale).toString().padStart(places, "0"),
  };
}

function write(parsed: Parsed, format: Format, decimals: number, locale: Decimal): string {
  const { money } = parsed;
  const value = parsed.value.percent
    ? reduced(parsed.value.n * 100n, parsed.value.d, false, true)
    : parsed.value;
  // Money is rounded to its two places, whatever the sum wrote.
  const places = value.money ? MONEY_DECIMALS : Math.max(MAX_DECIMALS, decimals);
  const { zero, whole, part } = digits(value, Math.min(places, MAX_DIGITS));
  // A tiny amount must not be written as nothing, and a huge one is no help.
  if ((zero && value.n !== 0n) || whole.length > MAX_DIGITS) fail();
  let fraction = part.replace(/0+$/, "");
  // As many decimals as the sum wrote; money shows both places or none.
  const cents = fraction !== "" || decimals > 0 ? MONEY_DECIMALS : 0;
  const least = value.money ? cents : decimals;
  fraction = fraction.padEnd(Math.min(least, MAX_DIGITS), "0");
  const point = format.decimal ?? (format.group === null ? locale : otherSign(format.group));
  const group = format.group;
  const head = group === null ? whole : whole.replace(/\B(?=(\d{3})+(?!\d))/g, () => group);
  let text = fraction === "" ? head : `${head}${point}${fraction}`;
  if (value.percent) text += parsed.percentSpaced === true ? " %" : "%";
  if (money !== null && value.money) {
    const gap = money.spaced ? " " : "";
    text = money.before ? `${money.sign}${gap}${text}` : `${text}${gap}${money.sign}`;
  }
  return value.n < 0n && !zero ? `-${text}` : text;
}

/**
 * The sum that ends `line` with `=` and its result; `null` for every other line. `locale` is the
 * decimal sign of the UI language, used only where the sum itself names none.
 */
export function lineCalculation(line: string, locale: Decimal): LineCalculation | null {
  if (line.length > MAX_LINE) return null;
  const text = line.trimEnd();
  if (!text.endsWith("=")) return null;
  const equals = text.length - 1;
  const head = text.slice(0, equals);
  // `==`, `<=`, `+=`, `:=` and an unfinished sum are none.
  if (/[=<>!~:+\-*/^]$/.test(head.trimEnd())) return null;
  // Inside `[[...]]` it is a title.
  if (head.lastIndexOf("[[") > head.lastIndexOf("]]")) return null;
  const body = head.slice(LINE_PREFIX.exec(head)?.[0].length ?? 0);
  // Same length, so every place in the line stays.
  const sum = sumTokens(body.replace(EMPHASIS, (marks) => "_".repeat(marks.length)));
  if (sum === null) return null;
  const chunks = new Map<Token, Chunk>();
  for (const token of sum.list) {
    if (token.kind !== "number") continue;
    const chunk = readChunk(token.text);
    if (chunk === null) return null;
    chunks.set(token, chunk);
  }
  const format = formatOf([...chunks.values()]);
  if (format === null) return null;
  const values = new Map<Token, Value>();
  let decimals = 0;
  try {
    for (const [token, chunk] of chunks) {
      const places = decimalsOf(chunk, format);
      decimals = Math.max(decimals, places);
      const plain = token.text.replace(/[.,'\u2019\u00A0\u202F]/g, "");
      values.set(token, reduced(BigInt(plain), 10n ** BigInt(places), false));
    }
    const parsed = parse(sum.list, sum.spaced, values);
    return { equals, result: write(parsed, format, decimals, locale) };
  } catch (error) {
    if (error instanceof NoResult) return null;
    throw error;
  }
}
