import { describe, expect, it } from "vitest";

import { lineCalculation, type Decimal } from "./calc";

const result = (line: string, locale: Decimal = ",") =>
  lineCalculation(line, locale)?.result ?? null;

describe("lineCalculation", () => {
  it.each([
    ["3 * 49,90 =", "149,70"],
    ["3*49.90=", "149.70"],
    ["2 + 3 * 4 =", "14"],
    ["(2 + 3) * 4 =", "20"],
    ["6 × 7 =", "42"],
    ["6 · 7 =", "42"],
    ["9 ÷ 2 =", "4,5"],
    ["10 - 2 - 3 =", "5"],
    ["2 ^ 3 ^ 2 =", "512"],
    ["-2^2 =", "-4"],
    ["2^-2 =", "0,25"],
    ["5 − 8 =", "-3"],
    ["0,1 + 0,2 =", "0,3"],
    ["0.1 + 0.2 =", "0.3"],
    ["1,50 * 2 =", "3,00"],
    ["1,5 * 1,5 =", "2,25"],
    ["1 / 3 =", "0,3333333333"],
    ["2 / 3 =", "0,6666666667"],
    ["0,125 * 8 =", "1,000"],
    ["200 + 19 % =", "238"],
    ["200 - 25% =", "150"],
    ["19 % * 200 =", "38"],
    ["200 * 19 % =", "38"],
    ["100 + 50 * 19 % =", "109,5"],
    ["5 % + 10 % =", "15 %"],
    ["1.234,56 + 1 =", "1.235,56"],
    ["1,234.56 + 1 =", "1,235.56"],
    ["1.234 + 0,5 =", "1.234,5"],
    ["1.234.567 * 1 =", "1.234.567"],
    ["1'234.50 + 1 =", "1'235.50"],
    ["1\u00a0234 + 1 =", "1\u00a0235"],
    ["1234,567 + 1 =", "1235,567"],
  ])("%s gives %s", (line, expected) => {
    expect(result(line)).toBe(expected);
  });

  it("writes the language's decimal sign where the sum has none", () => {
    expect(result("5 / 2 =", ",")).toBe("2,5");
    expect(result("5 / 2 =", ".")).toBe("2.5");
  });

  it("keeps the currency sign, before or after", () => {
    expect(result("3 * 49,90 € =")).toBe("149,70 €");
    expect(result("$5 + $2.50 =")).toBe("$7.50");
    expect(result("€ 100 / 3 =")).toBe("€ 33,33");
    expect(result("100 EUR + 19 % =")).toBe("119 EUR");
    expect(result("49,90 zł * 2 =")).toBe("99,80 zł");
    expect(result("100 € / 4 € =")).toBe("25");
    expect(result("2 € - 5 € =")).toBe("-3 €");
  });

  it("allows text and Markdown marks before the sum", () => {
    expect(result("Miete: 3 * 450 =")).toBe("1350");
    expect(result("Miete:3*450=")).toBe("1350");
    expect(result("- 3 + 4 =")).toBe("7");
    expect(result("1. 3 + 4 =")).toBe("7");
    expect(result("- [ ] 3 + 4 =")).toBe("7");
    expect(result("## 3 + 4 =")).toBe("7");
    expect(result("> 3 + 4 =  ")).toBe("7");
    expect(result("Also, 3 + 4 =")).toBe("7");
    expect(result("a = 3 + 4 =")).toBe("7");
    expect(result("Miete (warm) 3 * 450 =")).toBe("1350");
  });

  it.each([
    "",
    "=",
    "3 =",
    "-3 =",
    "19 % =",
    "3 + =",
    "3 + 4",
    "3 + 4 = 7",
    "3 + 4 ==",
    "3 <=",
    "x += 1 + 2 +=",
    "(2 + 3 =",
    "2 + 3) =",
    "10-5-2 =",
    "2(3) =",
    "3 4 + 1 =",
    "1 / 0 =",
    "0 ^ -1 =",
    "2 ^ 0,5 =",
    "2 ^ 100000 =",
    "9 ^ 100 ^ 100 =",
    "((((((((((((((((((((((1+1)))))))))))))))))))))) =",
    "1234567890123456789012345678901 + 1 =",
    "1.234 + 1 =",
    "2 * 1,500 =",
    "1,5 + 2.5 =",
    "1.1.2024 - 5 =",
    "24.12.-1 =",
    "2026-12-24 =",
    "Termin 12/24/2026 =",
    "0171-234-567 =",
    "10:00 - 2 =",
    "A4 + 2 =",
    "v2 + 3 =",
    ".5 + 1 =",
    "3 x 4 + 1 =",
    "Miete - 3 * 450 =",
    "3 Äpfel + 4 =",
    "1 € + 1 $ =",
    "5 € * 3 € =",
    "3 / 2 € =",
    "19 % + 5 =",
    "[[3 + 4 =",
    "http://example.com/?a=1+2=",
    "`3 + 4 =",
    "√9 + 1 =",
    "1 / 1000000000000 =",
    "two + two =",
  ])("shows nothing for %j", (line) => {
    expect(result(line)).toBeNull();
  });

  // A part that is dropped before the sum must not change what the line means.
  it.each([
    ["10 : 2 + 1 =", "6"],
    ["100 : 4 - 5 =", "20"],
    ["100 \u2013 20 + 5 =", "85"],
    ["100 \u2014 20 + 5 =", "85"],
    ["100 \u2212 20 + 5 =", "85"],
    ["3 \u2022 4 + 1 =", "13"],
    ["3 \u2219 4 + 1 =", "13"],
    ["3 \u22c5 4 + 1 =", "13"],
    ["3 \u00b7 4 + 1 =", "13"],
    ["3 \u2715 4 + 1 =", "13"],
    ["10 \u2215 2 + 3 =", "8"],
    ["\u2022 3 + 4 =", "7"],
    ["Miete \u2013 3 * 450 =", "1350"],
    ["Miete (warm) 3 * 450 =", "1350"],
    ["a = 3 + 4 =", "7"],
  ])("reads %j as %s", (line, expected) => {
    expect(result(line)).toBe(expected);
  });

  it.each([
    "3 mal 4 + 1 =",
    "3 times 4 + 1 =",
    "3 \u0445 4 + 1 =",
    "10 % von 200 + 5 =",
    "10% of 200 + 5 =",
    "2 + 3 mal 4 - 1 =",
    "10 plus 5 * 2 =",
    "20 geteilt durch 4 + 1 =",
    "5 EUR geteilt durch 4 + 1 =",
    "(2 + 3) mal 4 + 1 =",
    "\u221a 9 + 1 =",
    "sqrt (9) + 1 =",
    "Wurzel aus 9 + 1 =",
    "1, 5 + 2 =",
    "10:30 + 1 =",
    "10 :30 + 1 =",
  ])("shows nothing rather than a part of %j", (line) => {
    expect(result(line)).toBeNull();
  });

  // A word right before the first number makes such a sign a separator, not an operator.
  it.each([
    "Loyer 2026 : 3 * 450 =",
    "Facture 12 : 3 * 450 =",
    "Semaine 3 : 4 * 20 =",
    "Januar 2026 \u2013 3 * 450 =",
    "Januar 2026 \u2014 3 * 450 =",
    "Januar 2026 \u2212 3 * 450 =",
    "Punkt 3 \u2013 4 * 5 =",
    "Pos. 3 \u2022 4 * 5 =",
    "Pos. 3 \u2219 4 * 5 =",
    "Pos. 3 \u2715 4 * 5 =",
    "Pos. 3 \u22c5 4 * 5 =",
    "Pos. 3 \u00b7 4 * 5 =",
  ])("shows nothing for the numbered label in %j", (line) => {
    expect(result(line)).toBeNull();
  });

  it.each([
    ["10 : 2 + 1 =", "6"],
    ["100 \u2013 20 + 5 =", "85"],
    ["3 \u2022 4 + 1 =", "13"],
    ["(10 + 2) : 4 =", "3"],
    ["Miete: 900 : 3 =", "300"],
    ["**Miete:** 900 : 3 =", "300"],
    ["**Miete:** 3 * 450 =", "1350"],
    ["**Miete**: 3 * 450 =", "1350"],
    ["*Miete:* 3 * 450 =", "1350"],
    ["_Miete:_ 3 * 450 =", "1350"],
    ["__Miete__: 3 * 450 =", "1350"],
    ["Wurzelbehandlung: 200 + 50 =", "250"],
  ])("still reads %j as %s", (line, expected) => {
    expect(result(line)).toBe(expected);
  });

  // The root words of the app's twelve languages.
  it.each([
    "Wurzel aus 9 + 1 =",
    "square root of 9 + 1 =",
    "\u03c1\u03af\u03b6\u03b1 \u03c4\u03bf\u03c5 9 + 1 =",
    "ra\u00edz (9) + 1 =",
    "ra\u00edz cuadrada de 9 + 1 =",
    "Racine de 9 + 1 =",
    "radice di 9 + 1 =",
    "\u30eb\u30fc\u30c8 9 + 1 =",
    "pierwiastek z 9 + 1 =",
    "raiz de 9 + 1 =",
    "\u043a\u043e\u0440\u0435\u043d\u044c \u0438\u0437 9 + 1 =",
    "karek\u00f6k 9 + 1 =",
    "\u6839\u53f7 9 + 1 =",
  ])("takes %j for a root it cannot work out", (line) => {
    expect(result(line)).toBeNull();
  });

  it("rounds money to two places", () => {
    expect(result("2 \u20ac * 1,5 =")).toBe("3,00 \u20ac");
    expect(result("2 \u20ac * 2 =")).toBe("4 \u20ac");
    expect(result("0,125 \u20ac * 1 =")).toBe("0,13 \u20ac");
    expect(result("1,2345 EUR + 1 EUR =")).toBe("2,23 EUR");
  });

  it("says where the = stands", () => {
    expect(lineCalculation("a: 1+1 =  ", ".")?.equals).toBe(7);
  });

  it("looks at no endless line", () => {
    expect(result(`${"a".repeat(1000)} 1+1 =`)).toBeNull();
    expect(result(`${"1+".repeat(200)}1 =`)).toBeNull();
  });
});
