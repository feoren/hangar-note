// The small pictures of notes in the list and on cards (ADR 0080) of the README's images, drawn
// here like the route map (routeMap.ts): no file, and nothing of a real place or product in them.

import { drawSvg } from "./routeMap";

const SIDE = 96;

/** Four books, one leaning on the others, on a shelf. */
const BOOKS =
  `<rect width="96" height="96" fill="#f3e6d0"/><rect y="74" width="96" height="22" fill="#b98556"/>` +
  `<rect y="74" width="96" height="4" fill="#d3a273"/>` +
  `<rect x="13" y="20" width="16" height="54" rx="2" fill="#c8553d"/>` +
  `<path d="M13 30h16M13 62h16" stroke="#f3c9a5" stroke-width="3"/>` +
  `<rect x="30" y="28" width="13" height="46" rx="2" fill="#2f6f73"/>` +
  `<path d="M36.500 38v22" stroke="#bfe0d5" stroke-width="3" stroke-linecap="round"/>` +
  `<rect x="44" y="15" width="17" height="59" rx="2" fill="#34466f"/>` +
  `<path d="M44 26h17M44 31h17" stroke="#e8c468" stroke-width="2.500"/>` +
  `<g transform="rotate(-17 64 74)"><rect x="66" y="22" width="13" height="52" rx="2" fill="#e0a23c"/>` +
  `<path d="M66 33h13M66 62h13" stroke="#8a5a17" stroke-width="2.500"/></g>`;

/** A basil in its pot before a warm evening sky. */
const BALCONY =
  `<rect width="96" height="96" fill="#f8d9a8"/><circle cx="72" cy="26" r="13" fill="#fff1cd"/>` +
  `<path d="M0 60L22 46L40 58L66 42L96 60V96H0Z" fill="#dda06c"/>` +
  `<rect y="78" width="96" height="18" fill="#8d6748"/><rect y="78" width="96" height="4" fill="#a98060"/>` +
  `<path d="M47 58V34M47 52L34 42M47 48L61 38" stroke="#4d7a3a" stroke-width="3" stroke-linecap="round"/>` +
  `<g fill="#6aa84f"><ellipse cx="33" cy="39" rx="12" ry="8" transform="rotate(24 33 39)"/>` +
  `<ellipse cx="62" cy="35" rx="12" ry="8" transform="rotate(-26 62 35)"/>` +
  `<ellipse cx="37" cy="53" rx="10" ry="6.500" transform="rotate(12 37 53)"/>` +
  `<ellipse cx="59" cy="51" rx="10" ry="6.500" transform="rotate(-12 59 51)"/></g>` +
  `<ellipse cx="47" cy="25" rx="9" ry="13" fill="#86c166"/>` +
  `<path d="M47 16V34" stroke="#5b933f" stroke-width="2"/>` +
  `<path d="M31 60H63L59 84H35Z" fill="#c4593a"/><rect x="28" y="56" width="38" height="8" rx="2" fill="#db7450"/>`;

const DRAWN = { books: BOOKS, balcony: BALCONY } as const;

/** A drawn thumbnail as the backend cuts one: 96 px square. */
export async function drawPicture(name: keyof typeof DRAWN): Promise<unknown> {
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${String(SIDE)}" height="${String(SIDE)}" ` +
    `viewBox="0 0 96 96">${DRAWN[name]}</svg>`;
  return drawSvg(svg, { width: SIDE, height: SIDE });
}
