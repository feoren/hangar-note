// The picture in the note of the README's image scene: a small hand made route map of a made-up
// coast, drawn from the shapes below. No file and nothing of a real map is in it.

const WIDTH = 840;
const HEIGHT = 464;
/** Drawn larger than the note shows it, so it stays sharp in the enlarged screenshot. */
const SCALE = 2;

/** The coastline, from the upper edge down to the right edge; the land lies to its left. */
const COAST =
  "M560 -20 C540 40 600 70 640 96 C690 128 664 168 612 178 C566 187 548 214 566 246 " +
  "C586 282 640 288 676 316 C716 347 742 380 772 396 C806 414 834 420 880 424";
const LAND = `${COAST} L880 500 L-20 500 L-20 -20 Z`;

const INK = "#3b3a36";
const ROUTE = "#d3502b";

function tree(x: number, y: number, size = 1): string {
  return (
    `<g transform="translate(${String(x)} ${String(y)}) scale(${String(size)})">` +
    `<path d="M0 0V9" stroke="#7a5c3c" stroke-width="3"/>` +
    `<circle cy="-6" r="10" fill="#7fae6b"/><circle cx="-3" cy="-9" r="5" fill="#97c182"/></g>`
  );
}

function house(x: number, y: number, roof: string): string {
  return (
    `<g transform="translate(${String(x)} ${String(y)})">` +
    `<rect x="-9" y="-8" width="18" height="13" fill="#fffaf0"/>` +
    `<path d="M-12 -8L0 -18L12 -8Z" fill="${roof}"/>` +
    `<rect x="-2.5" y="-3" width="5" height="8" fill="#8a7357"/></g>`
  );
}

function boat(x: number, y: number, size: number): string {
  return (
    `<g transform="translate(${String(x)} ${String(y)}) scale(${String(size)})">` +
    `<path d="M-2 -4V-34L-20 -4Z" fill="#fffdf6"/><path d="M2 -4V-28L16 -4Z" fill="#f3b65a"/>` +
    `<path d="M-24 0H22L14 11H-16Z" fill="#a8492f"/>` +
    `<path d="M-32 17q8 -5 16 0t16 0t16 0" fill="none" stroke="#fff" stroke-width="2.5"/></g>`
  );
}

function waves(places: readonly (readonly [number, number])[]): string {
  return places
    .map(
      ([x, y]) =>
        `<path d="M${String(x)} ${String(y)}q7 -6 14 0t14 0" fill="none" stroke="#8fc0cf" ` +
        `stroke-width="2.5" stroke-linecap="round"/>`,
    )
    .join("");
}

/** A numbered stop of the route with its name beside it. */
function stop(at: number, x: number, y: number, name: string, dx: number, dy: number): string {
  return (
    `<circle cx="${String(x)}" cy="${String(y)}" r="16" fill="${ROUTE}" stroke="#fff" stroke-width="4"/>` +
    `<text x="${String(x)}" y="${String(y + 6.5)}" text-anchor="middle" font-size="18" ` +
    `font-weight="700" fill="#fff">${String(at)}</text>` +
    `<text x="${String(x + dx)}" y="${String(y + dy)}" font-size="21" font-weight="600" fill="${INK}" ` +
    `stroke="#f3f0dc" stroke-width="5" stroke-linejoin="round" paint-order="stroke">${name}</text>`
  );
}

const LIGHTHOUSE =
  `<g transform="translate(640 122)">` +
  `<path d="M0 -58L64 -74V-42Z" fill="#fbe08a" opacity=".75"/>` +
  `<path d="M-10 0L-7 -48H7L10 0Z" fill="#fffaf0"/>` +
  `<path d="M-9.2 -12L-8.2 -26H8.2L9.2 -12Z" fill="#c8452c"/>` +
  `<path d="M-7.6 -38L-7 -48H7L7.6 -38Z" fill="#c8452c"/>` +
  `<rect x="-6" y="-61" width="12" height="13" fill="#ffd45c"/>` +
  `<path d="M-9 -61L0 -72L9 -61Z" fill="${INK}"/><rect x="-10" y="-49" width="20" height="4" fill="${INK}"/></g>`;

const COMPASS =
  `<g transform="translate(782 62)"><circle r="30" fill="#f3f0dc"/>` +
  `<path d="M0 -20L7 0H-7Z" fill="${ROUTE}"/><path d="M0 20L7 0H-7Z" fill="#8b9a9c"/>` +
  `<text y="-34" text-anchor="middle" font-size="17" font-weight="700" fill="${INK}">N</text></g>`;

const SVG =
  `<svg xmlns="http://www.w3.org/2000/svg" width="${String(WIDTH * SCALE)}" height="${String(HEIGHT * SCALE)}" ` +
  `viewBox="0 0 ${String(WIDTH)} ${String(HEIGHT)}" font-family="Segoe UI, system-ui, sans-serif">` +
  `<rect width="${String(WIDTH)}" height="${String(HEIGHT)}" fill="#bfe0e8"/>` +
  // The shallow water, the beach and the land, each a step further in.
  `<path d="${COAST}" fill="none" stroke="#d3ecf0" stroke-width="64"/>` +
  `<path d="${LAND}" fill="#dfe8c6"/>` +
  `<path d="${COAST}" fill="none" stroke="#f2deb0" stroke-width="22"/>` +
  // The woods, the river and the roads.
  `<path d="M-20 40C60 10 170 20 200 70C226 116 150 150 90 146C40 142 -10 130 -20 120Z" fill="#c6d9a8"/>` +
  `<path d="M300 500C290 440 360 400 440 410C520 420 560 460 556 500Z" fill="#c6d9a8"/>` +
  `<path d="M-20 214C80 190 150 250 250 232C350 214 380 160 470 176C520 184 544 206 566 214" ` +
  `fill="none" stroke="#a5d3df" stroke-width="12"/>` +
  `<path d="M-20 330C120 320 230 330 330 300C420 272 470 250 540 262M330 300C340 220 330 120 380 -20` +
  `M330 300C300 360 250 420 240 500" fill="none" stroke="#fffdf4" stroke-width="13"/>` +
  // The railway to the station.
  `<path d="M-20 388C40 384 90 376 128 362" fill="none" stroke="#77736a" stroke-width="5"/>` +
  `<path d="M-20 388C40 384 90 376 128 362" fill="none" stroke="#f3f0dc" stroke-width="3" stroke-dasharray="9 9"/>` +
  [
    tree(46, 66),
    tree(84, 96, 1.15),
    tree(122, 60, 1.1),
    tree(158, 98),
    tree(62, 122, 0.9),
    tree(392, 446, 1.1),
    tree(436, 440),
    tree(482, 454, 1.1),
  ].join("") +
  [
    house(236, 288, "#c9673f"),
    house(266, 280, "#5f7f94"),
    house(392, 256, "#c9673f"),
    house(424, 246, "#8a6a9a"),
    house(400, 304, "#5f7f94"),
    house(434, 294, "#c9673f"),
  ].join("") +
  waves([
    [700, 150],
    [760, 190],
    [622, 226],
    [800, 280],
    [730, 262],
    [806, 350],
    [690, 34],
  ]) +
  boat(716, 226, 1) +
  boat(790, 154, 0.6) +
  LIGHTHOUSE +
  // The walk: from the station to the harbor, up to the lighthouse and down to the bay.
  `<path d="M150 352C230 340 290 330 340 306C420 272 470 256 532 254C500 200 540 150 604 134` +
  `M532 254C560 310 620 330 668 366" fill="none" stroke="#fff" stroke-width="10" stroke-linecap="round"/>` +
  `<path d="M150 352C230 340 290 330 340 306C420 272 470 256 532 254C500 200 540 150 604 134` +
  `M532 254C560 310 620 330 668 366" fill="none" stroke="${ROUTE}" stroke-width="5" ` +
  `stroke-dasharray="3 11" stroke-linecap="round"/>` +
  `<rect x="122" y="338" width="28" height="28" rx="6" fill="#2f5d7c" stroke="#fff" stroke-width="3"/>` +
  `<path d="M130 346h12v10h-12zM131 361l3 -4M141 361l-3 -4" fill="none" stroke="#fff" stroke-width="2.4"/>` +
  `<text x="100" y="330" font-size="19" fill="${INK}" stroke="#dfe8c6" stroke-width="5" paint-order="stroke">Station</text>` +
  stop(1, 532, 254, "Harbor", -92, -18) +
  stop(2, 604, 134, "Lighthouse", -128, -8) +
  stop(3, 668, 366, "Sandy Bay", -122, 22) +
  COMPASS +
  `<g transform="translate(28 438)"><path d="M0 -7V0H110V-7" fill="none" stroke="${INK}" stroke-width="2.5"/>` +
  `<text x="120" y="2" font-size="16" fill="${INK}">500 m</text></g></svg>`;

interface Drawn {
  mime: string;
  data: string;
}

/** An SVG as the backend answers a picture: a PNG of `size`, the middle of what is wider. */
export async function drawSvg(
  svg: string,
  size: { width: number; height: number },
): Promise<Drawn> {
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = size.width;
  canvas.height = size.height;
  const scale = Math.max(size.width / image.width, size.height / image.height);
  const [width, height] = [image.width * scale, image.height * scale];
  const draw = canvas.getContext("2d");
  if (draw) draw.imageSmoothingQuality = "high";
  draw?.drawImage(image, (size.width - width) / 2, (size.height - height) / 2, width, height);
  return { mime: "image/png", data: canvas.toDataURL("image/png").split(",")[1] ?? "" };
}

/** The map as the backend answers an image of a note. */
export const drawRouteMap = (): Promise<Drawn> =>
  drawSvg(SVG, { width: WIDTH * SCALE, height: HEIGHT * SCALE });

/** The map's thumbnail for the list and the cards: the 96 px square of its middle (ADR 0080). */
export const drawRouteThumbnail = (): Promise<Drawn> => drawSvg(SVG, { width: 96, height: 96 });
