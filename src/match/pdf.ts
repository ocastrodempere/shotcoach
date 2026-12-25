import {
  ACTION_KIND_LABELS,
  FOUL_LABELS,
  MISS_LABELS,
  TURNOVER_LABELS,
  ZONE_LABELS,
  computeBothTeamStats,
  computePlayTypeStats,
  computePlayerStats,
  computeQuarterStats,
  computeShotProfile,
  computeStreaks,
  computeZoneStats,
  formatClock,
  formatMinutes,
  fmtPct,
  isShot,
  playerIndex,
  type Match,
  type MatchEvent,
  type PlayerStats,
  type QuarterStats,
  type ShotEvent,
  type Side,
  type TeamStats,
  type ZoneStat,
} from './analytics';
import type { MatchMeta } from './api';
import {
  CORNER_X,
  CORNER_Z,
  COURT_HALF_WIDTH,
  COURT_LENGTH,
  COURT_ZONE_LABELS,
  FULL_COURT_LENGTH,
  HOOP_X,
  HOOP_Z,
  PAINT_HALF,
  PAINT_LEN,
  RIM_RADIUS_M,
  THREE_RADIUS,
} from './courtZones';
import { PDF_FONT_ASSETS, PDF_LOGO_ASSET, type PdfFontKey } from './pdfAssets';
import { zoneFillColor, zoneTextColor } from './zones';

type RGB = [number, number, number];
type Align = 'left' | 'right' | 'center';
type ChipTone = 'made' | 'miss' | 'neutral' | 'gold' | 'brand' | 'home' | 'away';

function hex(value: string): RGB {
  const v = value.replace('#', '');
  return [parseInt(v.slice(0, 2), 16) / 255, parseInt(v.slice(2, 4), 16) / 255, parseInt(v.slice(4, 6), 16) / 255];
}

function mix(a: RGB, b: RGB, t: number): RGB {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}

// Mirrors the semantic tokens in src/match/match.css so the PDF reads as the same product.
const C = {
  paper: hex('#f1eee5'),
  paper2: hex('#e6e2d5'),
  surface: hex('#fbfaf6'),
  ink: hex('#14191f'),
  ink2: hex('#3b444e'),
  ink3: hex('#5c6672'),
  rule: hex('#cfc9b9'),
  rule2: hex('#a9a28f'),
  brand: hex('#0054a6'),
  brandInk: hex('#00427f'),
  home: hex('#0054a6'),
  away: hex('#3f4a56'),
  made: hex('#1b7a44'),
  miss: hex('#b3261e'),
  gold: hex('#8a5a00'),
  arena: hex('#0b1a2b'),
  arenaInk: hex('#f0f3f6'),
  arena2Ink: hex('#b9c6d4'),
  teamHomeArena: hex('#5fa3e0'),
  teamAwayArena: hex('#c3ccd6'),
  white: [1, 1, 1] as RGB,
  rim: hex('#c2410c'),
};

const PAGE_W = 595.28;
const PAGE_H = 841.89;
const MARGIN = 40;
const FOOTER_H = 28;
const CONTENT_TOP = 58;

const FONT_ORDER: PdfFontKey[] = ['body', 'bodyMedium', 'bodySemi', 'bodyBold', 'displaySemi', 'display', 'displayBold'];
const FONT_RES = Object.fromEntries(FONT_ORDER.map((key, i) => [key, `/F${i + 1}`])) as Record<PdfFontKey, string>;

const WINANSI_EXTRA: Record<number, number> = {
  0x20ac: 0x80,
  0x201a: 0x82,
  0x0192: 0x83,
  0x201e: 0x84,
  0x2026: 0x85,
  0x2020: 0x86,
  0x2021: 0x87,
  0x02c6: 0x88,
  0x2030: 0x89,
  0x0160: 0x8a,
  0x2039: 0x8b,
  0x0152: 0x8c,
  0x017d: 0x8e,
  0x2018: 0x91,
  0x2019: 0x92,
  0x201c: 0x93,
  0x201d: 0x94,
  0x2022: 0x95,
  0x2013: 0x96,
  0x2014: 0x97,
  0x02dc: 0x98,
  0x2122: 0x99,
  0x0161: 0x9a,
  0x203a: 0x9b,
  0x0153: 0x9c,
  0x017e: 0x9e,
  0x0178: 0x9f,
};

function winAnsiCodes(text: string): number[] {
  const out: number[] = [];
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0x3f;
    const mapped = WINANSI_EXTRA[code];
    if (mapped != null) out.push(mapped);
    else if (code <= 0xff) out.push(code);
    else out.push(0x3f);
  }
  return out;
}

function fitFontSize(
  doc: PdfDoc,
  text: string,
  maxWidth: number,
  font: PdfFontKey,
  startSize: number,
  minSize: number,
  tracking = 0,
): number {
  let size = startSize;
  while (size > minSize && doc.measure(text, size, font, tracking) > maxWidth) size -= 1;
  return size;
}

function measureText(text: string, size: number, font: PdfFontKey, tracking = 0): number {
  const widths = PDF_FONT_ASSETS[font].widths;
  const codes = winAnsiCodes(text);
  let w = 0;
  for (const code of codes) {
    const idx = code - 32;
    w += ((idx >= 0 && idx < widths.length ? widths[idx] : 0) / 1000) * size;
  }
  if (tracking && codes.length > 1) w += tracking * (codes.length - 1);
  return w;
}

interface Cell {
  text?: string;
  font?: PdfFontKey;
  size?: number;
  color?: RGB;
  align?: Align;
  prefix?: 'team' | 'zone';
  team?: Side;
  zoneColor?: RGB;
  jersey?: string;
  sub?: string;
  chip?: { label: string; tone: ChipTone };
  bold?: boolean;
}

interface TableRow {
  cells: Cell[];
  total?: boolean;
  groupStart?: boolean;
}

interface TableOptions {
  align?: Align[];
  fontSize?: number;
  headerSize?: number;
  rowH?: number;
  headerH?: number;
  x0?: number;
  maxWidth?: number;
  after?: number;
}

function chipColor(tone: ChipTone): RGB {
  switch (tone) {
    case 'made':
      return C.made;
    case 'miss':
      return C.miss;
    case 'gold':
      return C.gold;
    case 'brand':
      return C.brandInk;
    case 'home':
      return C.home;
    case 'away':
      return C.away;
    default:
      return C.ink2;
  }
}

function drawChip(doc: PdfDoc, x: number, y: number, label: string, tone: ChipTone, bg: RGB, align: Align = 'left'): number {
  const size = 6.2;
  const fg = chipColor(tone);
  const border = mix(bg, fg, 0.45);
  const tw = doc.measure(label, size, 'bodySemi');
  const w = tw + 6;
  const h = 10;
  let cx = x;
  if (align === 'right') cx = x - w;
  else if (align === 'center') cx = x - w / 2;
  doc.rect(cx, y, w, h, bg, border, 0.6, 2);
  doc.text(cx + 3, y + (h - size) / 2, label, { font: 'bodySemi', size, color: fg });
  return w;
}

class PdfDoc {
  private pages: number[][] = [];
  private current: number[] = [];
  readonly pageW = PAGE_W;
  readonly pageH = PAGE_H;
  readonly margin = MARGIN;
  readonly contentW = PAGE_W - 2 * MARGIN;
  y = CONTENT_TOP;
  mastheadRight: string;

  constructor(mastheadRight: string) {
    this.mastheadRight = mastheadRight;
    this.startPage();
  }

  private startPage() {
    this.current = [];
    this.pages.push(this.current);
    this.y = CONTENT_TOP;
    this.rect(0, 0, PAGE_W, PAGE_H, C.paper);
    this.image('Im1', MARGIN, 14, 19, 19);
    this.text(MARGIN + 25, 13.5, 'ShotCoach', { font: 'displayBold', size: 15, color: C.ink, tracking: 0.15 });
    this.text(MARGIN + 25, 28.5, 'Análisis de partido', { font: 'bodyMedium', size: 6.4, color: C.ink3 });
    this.text(PAGE_W - MARGIN, 20, this.mastheadRight, { font: 'bodyMedium', size: 7.2, color: C.ink3, align: 'right' });
    this.line(MARGIN, 43, PAGE_W - MARGIN, 43, C.ink, 2);
  }

  addPage() {
    this.startPage();
  }

  ensure(height: number) {
    if (this.y + height > PAGE_H - MARGIN - FOOTER_H) this.addPage();
  }

  private raw(s: string) {
    for (let i = 0; i < s.length; i++) this.current.push(s.charCodeAt(i) & 0xff);
  }

  private pushText(text: string) {
    this.current.push(0x28);
    for (const b of winAnsiCodes(text)) {
      if (b === 0x28 || b === 0x29 || b === 0x5c) this.current.push(0x5c);
      this.current.push(b);
    }
    this.current.push(0x29);
  }

  setFill(c: RGB) {
    this.raw(`${c[0].toFixed(3)} ${c[1].toFixed(3)} ${c[2].toFixed(3)} rg\n`);
  }

  setStroke(c: RGB) {
    this.raw(`${c[0].toFixed(3)} ${c[1].toFixed(3)} ${c[2].toFixed(3)} RG\n`);
  }

  private roundRectPath(x: number, y: number, w: number, h: number, radius: number) {
    const r = Math.min(radius, w / 2, h / 2);
    const x0 = x;
    const x1 = x + w;
    const yTop = PAGE_H - y;
    const yBot = PAGE_H - (y + h);
    const k = 0.5522847498 * r;
    const p = (v: number) => v.toFixed(2);
    this.raw(`${p(x0 + r)} ${p(yTop)} m\n`);
    this.raw(`${p(x1 - r)} ${p(yTop)} l\n`);
    this.raw(`${p(x1 - r + k)} ${p(yTop)} ${p(x1)} ${p(yTop - r + k)} ${p(x1)} ${p(yTop - r)} c\n`);
    this.raw(`${p(x1)} ${p(yBot + r)} l\n`);
    this.raw(`${p(x1)} ${p(yBot + r - k)} ${p(x1 - r + k)} ${p(yBot)} ${p(x1 - r)} ${p(yBot)} c\n`);
    this.raw(`${p(x0 + r)} ${p(yBot)} l\n`);
    this.raw(`${p(x0 + r - k)} ${p(yBot)} ${p(x0)} ${p(yBot + r - k)} ${p(x0)} ${p(yBot + r)} c\n`);
    this.raw(`${p(x0)} ${p(yTop - r)} l\n`);
    this.raw(`${p(x0)} ${p(yTop - r + k)} ${p(x0 + r - k)} ${p(yTop)} ${p(x0 + r)} ${p(yTop)} c\n`);
    this.raw('h\n');
  }

  rect(x: number, y: number, w: number, h: number, fill?: RGB, stroke?: RGB, lw = 1, radius = 0) {
    if (!fill && !stroke) return;
    if (fill) this.setFill(fill);
    if (stroke) {
      this.setStroke(stroke);
      this.raw(`${lw.toFixed(2)} w\n`);
    }
    if (radius > 0) this.roundRectPath(x, y, w, h, radius);
    else this.raw(`${x.toFixed(2)} ${(PAGE_H - y - h).toFixed(2)} ${w.toFixed(2)} ${h.toFixed(2)} re\n`);
    if (fill && stroke) this.raw('B\n');
    else if (fill) this.raw('f\n');
    else this.raw('S\n');
  }

  line(x1: number, y1: number, x2: number, y2: number, color: RGB = C.ink, lw = 1, dash?: number[]) {
    this.setStroke(color);
    this.raw(`${lw.toFixed(2)} w\n`);
    if (dash) this.raw(`[${dash.map((d) => d.toFixed(1)).join(' ')}] 0 d\n`);
    this.raw(`${x1.toFixed(2)} ${(PAGE_H - y1).toFixed(2)} m ${x2.toFixed(2)} ${(PAGE_H - y2).toFixed(2)} l S\n`);
    if (dash) this.raw('[] 0 d\n');
  }

  polyline(points: Array<[number, number]>, color: RGB = C.ink, lw = 1, close = false) {
    if (points.length < 2) return;
    this.setStroke(color);
    this.raw(`${lw.toFixed(2)} w\n`);
    points.forEach(([x, y], i) => {
      this.raw(`${x.toFixed(2)} ${(PAGE_H - y).toFixed(2)} ${i === 0 ? 'm' : 'l'}\n`);
    });
    if (close) this.raw('h\n');
    this.raw('S\n');
  }

  polygon(points: Array<[number, number]>, fill?: RGB, stroke?: RGB, lw = 1) {
    if (points.length < 3 || (!fill && !stroke)) return;
    if (fill) this.setFill(fill);
    if (stroke) {
      this.setStroke(stroke);
      this.raw(`${lw.toFixed(2)} w\n`);
    }
    points.forEach(([x, y], i) => {
      this.raw(`${x.toFixed(2)} ${(PAGE_H - y).toFixed(2)} ${i === 0 ? 'm' : 'l'}\n`);
    });
    this.raw('h\n');
    if (fill && stroke) this.raw('B\n');
    else if (fill) this.raw('f\n');
    else this.raw('S\n');
  }

  circle(cx: number, cy: number, r: number, fill?: RGB, stroke?: RGB, lw = 1) {
    if (!fill && !stroke) return;
    const k = 0.5522847498 * r;
    const py = PAGE_H - cy;
    if (fill) this.setFill(fill);
    if (stroke) {
      this.setStroke(stroke);
      this.raw(`${lw.toFixed(2)} w\n`);
    }
    this.raw(`${(cx + r).toFixed(2)} ${py.toFixed(2)} m\n`);
    this.raw(`${(cx + r).toFixed(2)} ${(py + k).toFixed(2)} ${(cx + k).toFixed(2)} ${(py + r).toFixed(2)} ${cx.toFixed(2)} ${(py + r).toFixed(2)} c\n`);
    this.raw(`${(cx - k).toFixed(2)} ${(py + r).toFixed(2)} ${(cx - r).toFixed(2)} ${(py + k).toFixed(2)} ${(cx - r).toFixed(2)} ${py.toFixed(2)} c\n`);
    this.raw(`${(cx - r).toFixed(2)} ${(py - k).toFixed(2)} ${(cx - k).toFixed(2)} ${(py - r).toFixed(2)} ${cx.toFixed(2)} ${(py - r).toFixed(2)} c\n`);
    this.raw(`${(cx + k).toFixed(2)} ${(py - r).toFixed(2)} ${(cx + r).toFixed(2)} ${(py - k).toFixed(2)} ${(cx + r).toFixed(2)} ${py.toFixed(2)} c\n`);
    this.raw('h\n');
    if (fill && stroke) this.raw('B\n');
    else if (fill) this.raw('f\n');
    else this.raw('S\n');
  }

  image(name: string, x: number, y: number, w: number, h: number) {
    this.raw(`q ${w.toFixed(2)} 0 0 ${h.toFixed(2)} ${x.toFixed(2)} ${(PAGE_H - y - h).toFixed(2)} cm /${name} Do Q\n`);
  }

  measure(text: string, size: number, font: PdfFontKey = 'body', tracking = 0): number {
    return measureText(text, size, font, tracking);
  }

  text(
    x: number,
    y: number,
    text: string,
    opts: { font?: PdfFontKey; size?: number; color?: RGB; align?: Align; tracking?: number } = {},
  ) {
    const size = opts.size ?? 8;
    const font = opts.font ?? 'body';
    const color = opts.color ?? C.ink;
    const tracking = opts.tracking ?? 0;
    const w = measureText(text, size, font, tracking);
    let tx = x;
    if (opts.align === 'center') tx = x - w / 2;
    else if (opts.align === 'right') tx = x - w;
    this.setFill(color);
    this.raw(
      `BT ${FONT_RES[font]} ${size.toFixed(2)} Tf ${tracking.toFixed(2)} Tc ${tx.toFixed(2)} ${(PAGE_H - (y + size * 0.8)).toFixed(2)} Td `,
    );
    this.pushText(text);
    this.raw(' Tj ET\n');
  }

  wrapText(text: string, maxWidth: number, size: number, font: PdfFontKey = 'body', tracking = 0): string[] {
    const words = text.split(/\s+/).filter(Boolean);
    const lines: string[] = [];
    let line = '';
    const flush = () => {
      if (line) {
        lines.push(line);
        line = '';
      }
    };
    for (const word of words) {
      const candidate = line ? `${line} ${word}` : word;
      if (this.measure(candidate, size, font, tracking) <= maxWidth) {
        line = candidate;
        continue;
      }
      flush();
      if (this.measure(word, size, font, tracking) <= maxWidth) {
        line = word;
        continue;
      }
      let chunk = '';
      for (const ch of word) {
        if (chunk && this.measure(chunk + ch, size, font, tracking) > maxWidth) {
          lines.push(chunk);
          chunk = ch;
        } else {
          chunk += ch;
        }
      }
      line = chunk;
    }
    flush();
    return lines.length ? lines : [''];
  }

  ellipsize(text: string, maxWidth: number, size: number, font: PdfFontKey = 'body', tracking = 0): string {
    if (this.measure(text, size, font, tracking) <= maxWidth) return text;
    const ell = '…';
    let lo = 0;
    let hi = text.length;
    while (lo < hi) {
      const mid = Math.ceil((lo + hi) / 2);
      if (this.measure(text.slice(0, mid) + ell, size, font, tracking) <= maxWidth) lo = mid;
      else hi = mid - 1;
    }
    return text.slice(0, lo).trimEnd() + ell;
  }

  paragraph(
    x: number,
    y: number,
    text: string,
    maxWidth: number,
    opts: { font?: PdfFontKey; size?: number; color?: RGB; lineHeight?: number; tracking?: number } = {},
  ): number {
    const size = opts.size ?? 7.2;
    const font = opts.font ?? 'bodyMedium';
    const color = opts.color ?? C.ink3;
    const lineHeight = opts.lineHeight ?? 1.4;
    const tracking = opts.tracking ?? 0;
    const lines = this.wrapText(text, maxWidth, size, font, tracking);
    lines.forEach((line, i) => this.text(x, y + i * size * lineHeight, line, { font, size, color, tracking }));
    return y + lines.length * size * lineHeight;
  }

  sectionTitle(title: string, sub?: string) {
    this.ensure(34);
    this.text(MARGIN, this.y, title, { font: 'display', size: 16, color: C.ink, tracking: 0.1 });
    if (sub) this.text(PAGE_W - MARGIN, this.y + 5, sub, { font: 'bodyMedium', size: 7.2, color: C.ink3, align: 'right' });
    this.y += 20;
    this.line(MARGIN, this.y, PAGE_W - MARGIN, this.y, C.ink, 1.5);
    this.y += 8;
  }

  subTitle(x: number, y: number, w: number, title: string, sub?: string): number {
    this.text(x, y, title, { font: 'display', size: 12.5, color: C.ink, tracking: 0.1 });
    if (sub) this.text(x + w, y + 3, sub, { font: 'bodyMedium', size: 6.6, color: C.ink3, align: 'right' });
    y += 16;
    this.line(x, y, x + w, y, C.ink, 1.5);
    return y + 6;
  }

  table(headers: string[], rows: TableRow[], colWidths: number[], opts: TableOptions = {}) {
    const x0 = opts.x0 ?? MARGIN;
    const maxWidth = opts.maxWidth ?? this.contentW;
    const rawTotal = colWidths.reduce((a, b) => a + b, 0);
    const scale = rawTotal > maxWidth ? maxWidth / rawTotal : 1;
    const widths = colWidths.map((w) => w * scale);
    const totalW = widths.reduce((a, b) => a + b, 0);
    const fontSize = opts.fontSize ?? 7.5;
    const headerSize = opts.headerSize ?? 6.4;
    const rowH = opts.rowH ?? 15;
    const headerH = opts.headerH ?? 12;
    const aligns = opts.align ?? headers.map(() => 'left' as Align);
    const drawHeader = () => {
      let x = x0;
      headers.forEach((h, i) => {
        const align = aligns[i] ?? 'left';
        const tx = align === 'right' ? x + widths[i] - 2 : align === 'center' ? x + widths[i] / 2 : x + 2;
        this.text(tx, this.y, h, { font: 'bodySemi', size: headerSize, color: C.ink3, align });
        x += widths[i];
      });
      this.y += headerH;
      this.line(x0, this.y, x0 + totalW, this.y, C.ink, 1.5);
      this.y += 4;
    };
    this.ensure(headerH + rowH + 6);
    drawHeader();
    for (const row of rows) {
      if (this.y + rowH > PAGE_H - MARGIN - FOOTER_H) {
        this.addPage();
        drawHeader();
      }
      const y = this.y;
      if (row.total) {
        this.rect(x0, y, totalW, rowH, C.paper2);
        this.line(x0, y, x0 + totalW, y, C.ink, 1.5);
      } else if (row.groupStart) {
        this.line(x0, y, x0 + totalW, y, C.rule2, 0.8);
      }
      const bg = row.total ? C.paper2 : C.paper;
      let x = x0;
      row.cells.forEach((cell, i) => {
        const w = widths[i] ?? 0;
        const align = cell.align ?? aligns[i] ?? 'left';
        const font = cell.font ?? (cell.bold ? 'bodyBold' : 'body');
        const size = cell.size ?? fontSize;
        const color = cell.color ?? C.ink;
        if (cell.chip) {
          const cy = y + (rowH - 10) / 2;
          const cx = align === 'right' ? x + w - 2 : align === 'center' ? x + w / 2 : x + 2;
          drawChip(this, cx, cy, cell.chip.label, cell.chip.tone, bg, align);
        } else if (cell.sub) {
          let tx = x + 2;
          if (cell.jersey) {
            this.text(tx, y + 3.5, cell.jersey, { font: 'display', size: size - 0.5, color: C.ink3 });
            tx += this.measure(cell.jersey, size - 0.5, 'display') + 4;
          }
          this.text(tx, y + 3, this.ellipsize(cell.text ?? '', x + w - 2 - tx, size, 'bodySemi'), {
            font: 'bodySemi',
            size,
            color: C.ink,
          });
          this.text(tx, y + 11.5, this.ellipsize(cell.sub, x + w - 2 - tx, 5.8, 'bodyMedium'), {
            font: 'bodyMedium',
            size: 5.8,
            color: C.ink3,
          });
        } else {
          let tx = x + 2;
          let avail = w - 4;
          let textAlign = align;
          if (cell.prefix === 'team') {
            this.circle(x + 4.5, y + rowH / 2, 2.2, cell.team === 'away' ? C.away : C.home);
            tx = x + 10;
            avail = w - 12;
            textAlign = 'left';
          } else if (cell.prefix === 'zone') {
            this.rect(x + 2, y + rowH / 2 - 2.5, 5, 5, cell.zoneColor ?? C.rule2, undefined, 0, 1);
            tx = x + 11;
            avail = w - 13;
            textAlign = 'left';
          }
          if (cell.jersey) {
            this.text(tx, y + (rowH - size) / 2, cell.jersey, { font: 'display', size: size - 0.5, color: C.ink3 });
            const jw = this.measure(cell.jersey, size - 0.5, 'display') + 4;
            tx += jw;
            avail -= jw;
          }
          const shown = this.ellipsize(cell.text ?? '', avail, size, font);
          const ax = textAlign === 'right' ? tx + avail : textAlign === 'center' ? tx + avail / 2 : tx;
          this.text(ax, y + (rowH - size) / 2, shown, { font, size, color, align: textAlign });
        }
        x += w;
      });
      this.line(x0, y + rowH, x0 + totalW, y + rowH, C.rule, 0.6);
      this.y += rowH;
    }
    this.y += opts.after ?? 8;
  }

  finish(footerLeft: string): Uint8Array {
    const total = this.pages.length;
    this.pages.forEach((content, i) => {
      this.current = content;
      this.line(MARGIN, PAGE_H - 34, PAGE_W - MARGIN, PAGE_H - 34, C.rule, 0.6);
      this.text(MARGIN, PAGE_H - 28, this.ellipsize(footerLeft, this.contentW - 70, 7, 'bodyMedium'), {
        font: 'bodyMedium',
        size: 7,
        color: C.ink3,
      });
      this.text(PAGE_W - MARGIN, PAGE_H - 28, `Página ${i + 1} / ${total}`, {
        font: 'bodyMedium',
        size: 7,
        color: C.ink3,
        align: 'right',
      });
    });
    return buildPdfBytes(this.pages);
  }
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

const FONT_BYTES_CACHE = new Map<PdfFontKey, Uint8Array>();
function fontBytes(key: PdfFontKey): Uint8Array {
  let bytes = FONT_BYTES_CACHE.get(key);
  if (!bytes) {
    bytes = base64ToBytes(PDF_FONT_ASSETS[key].base64);
    FONT_BYTES_CACHE.set(key, bytes);
  }
  return bytes;
}

let logoCache: { rgb: Uint8Array; alpha: Uint8Array } | null = null;
function logoBytes(): { rgb: Uint8Array; alpha: Uint8Array } {
  if (!logoCache) {
    logoCache = {
      rgb: base64ToBytes(PDF_LOGO_ASSET.rgbBase64),
      alpha: base64ToBytes(PDF_LOGO_ASSET.alphaBase64),
    };
  }
  return logoCache;
}

function ascii(s: string): Uint8Array {
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i) & 0xff;
  return out;
}

function concatBytes(...parts: Uint8Array[]): Uint8Array {
  const total = parts.reduce((a, b) => a + b.length, 0);
  const out = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}

function buildPdfBytes(pages: number[][]): Uint8Array {
  const chunks: Array<{ id: number; data: Uint8Array }> = [];
  let nextId = 3;
  const fontObjs = FONT_ORDER.map((key) => ({ key, fontId: nextId++, descId: nextId++, fileId: nextId++ }));
  const imageId = nextId++;
  const smaskId = nextId++;
  const pageObjs = pages.map((content) => ({ pageId: nextId++, contentId: nextId++, content }));
  const kids = pageObjs.map((p) => `${p.pageId} 0 R`).join(' ');
  chunks.push({ id: 1, data: ascii('<< /Type /Catalog /Pages 2 0 R >>') });
  chunks.push({ id: 2, data: ascii(`<< /Type /Pages /Kids [${kids}] /Count ${pageObjs.length} >>`) });
  for (const f of fontObjs) {
    const asset = PDF_FONT_ASSETS[f.key];
    chunks.push({
      id: f.fontId,
      data: ascii(
        `<< /Type /Font /Subtype /TrueType /BaseFont /${asset.psName} /FirstChar 32 /LastChar 255 /Widths [${asset.widths.join(' ')}] /Encoding /WinAnsiEncoding /FontDescriptor ${f.descId} 0 R >>`,
      ),
    });
    chunks.push({
      id: f.descId,
      data: ascii(
        `<< /Type /FontDescriptor /FontName /${asset.psName} /Flags 32 /FontBBox [${asset.bbox.join(' ')}] /ItalicAngle 0 /Ascent ${asset.ascent} /Descent ${asset.descent} /CapHeight ${asset.capHeight} /StemV 80 /FontFile2 ${f.fileId} 0 R >>`,
      ),
    });
    const bytes = fontBytes(f.key);
    chunks.push({
      id: f.fileId,
      data: concatBytes(ascii(`<< /Length ${bytes.length} /Length1 ${bytes.length} >>\nstream\n`), bytes, ascii('\nendstream')),
    });
  }
  const logo = logoBytes();
  const rgbHead = ascii(
    `<< /Type /XObject /Subtype /Image /Width ${PDF_LOGO_ASSET.width} /Height ${PDF_LOGO_ASSET.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length ${logo.rgb.length} /SMask ${smaskId} 0 R >>\nstream\n`,
  );
  chunks.push({ id: imageId, data: concatBytes(rgbHead, logo.rgb, ascii('\nendstream')) });
  const alphaHead = ascii(
    `<< /Type /XObject /Subtype /Image /Width ${PDF_LOGO_ASSET.width} /Height ${PDF_LOGO_ASSET.height} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length ${logo.alpha.length} >>\nstream\n`,
  );
  chunks.push({ id: smaskId, data: concatBytes(alphaHead, logo.alpha, ascii('\nendstream')) });
  const fontRes = fontObjs.map((f, i) => `/F${i + 1} ${f.fontId} 0 R`).join(' ');
  for (const p of pageObjs) {
    chunks.push({
      id: p.pageId,
      data: ascii(
        `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${PAGE_W} ${PAGE_H}] /Resources << /Font << ${fontRes} >> /XObject << /Im1 ${imageId} 0 R >> >> /Contents ${p.contentId} 0 R >>`,
      ),
    });
    const contentBytes = new Uint8Array(p.content);
    chunks.push({
      id: p.contentId,
      data: concatBytes(ascii(`<< /Length ${contentBytes.length} >>\nstream\n`), contentBytes, ascii('\nendstream')),
    });
  }
  chunks.sort((a, b) => a.id - b.id);
  const out: number[] = [];
  const pushBytes = (b: Uint8Array) => {
    for (let i = 0; i < b.length; i++) out.push(b[i]);
  };
  pushBytes(ascii('%PDF-1.4\n'));
  pushBytes(new Uint8Array([0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a]));
  const offsets: number[] = new Array(chunks.length + 1).fill(0);
  for (const c of chunks) {
    offsets[c.id] = out.length;
    pushBytes(ascii(`${c.id} 0 obj\n`));
    pushBytes(c.data);
    pushBytes(ascii('\nendobj\n'));
  }
  const xrefPos = out.length;
  pushBytes(ascii(`xref\n0 ${chunks.length + 1}\n`));
  pushBytes(ascii('0000000000 65535 f \n'));
  for (let i = 1; i <= chunks.length; i++) {
    pushBytes(ascii(`${String(offsets[i]).padStart(10, '0')} 00000 n \n`));
  }
  pushBytes(ascii(`trailer\n<< /Size ${chunks.length + 1} /Root 1 0 R >>\nstartxref\n${xrefPos}\n%%EOF\n`));
  return new Uint8Array(out);
}

function teamLabel(match: Match, side: Side): string {
  return match.teams[side].name || (side === 'home' ? 'Local' : 'Visitante');
}

function signed(n: number): string {
  return n > 0 ? `+${n}` : `${n}`;
}

function shotDisplayPoint(shot: ShotEvent): { x: number; z: number } {
  let raw: { x: number; z: number };
  if (typeof shot.courtX === 'number' && typeof shot.courtZ === 'number') raw = { x: shot.courtX, z: shot.courtZ };
  else raw = { x: (shot.u - 0.5) * 15, z: shot.v * 14 };
  return shot.team === 'away' ? { x: -raw.x, z: 28 - raw.z } : raw;
}

function slugFor(match: Match): string {
  return (match.id || 'partido').replace(/[^a-z0-9]+/gi, '-').toLowerCase();
}

function dateLabel(match: Match): string {
  try {
    return new Date(match.date).toLocaleDateString('es-ES', { day: 'numeric', month: 'long', year: 'numeric' });
  } catch {
    return match.date;
  }
}

function eventLine(ev: MatchEvent, match: Match): { title: string; sub: string; tone: 'made' | 'miss' | 'neutral' } {
  const idx = playerIndex(match);
  const name = (id?: string) => (id ? idx.get(id)?.name ?? id : '');
  if (ev.type === 'shot') {
    const made = ev.outcome === 'made';
    if (ev.shotType === 'FT') {
      return {
        title: `${name(ev.player)} ${made ? 'anota' : 'falla'} el tiro libre${ev.ft ? ` (${ev.ft.index}/${ev.ft.total})` : ''}`,
        sub: ev.ft?.fouledBy ? `Falta de ${name(ev.ft.fouledBy)}` : '',
        tone: made ? 'made' : 'miss',
      };
    }
    const kind = ev.shotType === '3P' ? 'triple' : 'canasta de 2';
    const extras: string[] = [ZONE_LABELS[ev.zone] ?? ev.zone, ev.playType];
    if (ev.assistedBy) extras.push(`asist. ${name(ev.assistedBy)}`);
    if (ev.blockedBy) extras.push(`tapón de ${name(ev.blockedBy)}`);
    if (!made && ev.missType) extras.push(MISS_LABELS[ev.missType] ?? ev.missType);
    if (ev.andOne) extras.push('y adicional');
    return {
      title: `${name(ev.player)} ${made ? `anota ${kind}` : `falla ${kind}`}`,
      sub: extras.join(', '),
      tone: made ? 'made' : 'miss',
    };
  }
  if (ev.type === 'rebound') {
    return {
      title: `${name(ev.player)} captura rebote ${ev.offDef === 'off' ? 'ofensivo' : 'defensivo'}`,
      sub: '',
      tone: 'neutral',
    };
  }
  if (ev.type === 'turnover') {
    return {
      title: `${name(ev.player)}, ${TURNOVER_LABELS[ev.kind] ?? ev.kind}`,
      sub: ev.stolenBy ? `Robo de ${name(ev.stolenBy)}` : '',
      tone: 'neutral',
    };
  }
  if (ev.type === 'foul') {
    return {
      title: `${name(ev.player)}, ${FOUL_LABELS[ev.kind] ?? ev.kind}`,
      sub: ev.onPlayer ? `Sobre ${name(ev.onPlayer)}` : '',
      tone: 'neutral',
    };
  }
  if (ev.type === 'timeout') return { title: `Tiempo muerto ${teamLabel(match, ev.team)}`, sub: '', tone: 'neutral' };
  if (ev.type === 'sub') {
    return {
      title: `Cambio ${match.teams[ev.team].short}: entra ${name(ev.playerIn)}`,
      sub: `Sale ${name(ev.playerOut)}`,
      tone: 'neutral',
    };
  }
  if (ev.type === 'action') {
    const label = ACTION_KIND_LABELS[ev.kind] ?? ev.kind;
    const team = teamLabel(match, ev.team);
    const dur = ev.tEnd && ev.tEnd > ev.t ? ` · ${(ev.tEnd - ev.t).toFixed(1).replace('.', ',')} s` : '';
    if (ev.kind === 'ataque') return { title: `${team}: ${ev.detail || label}`, sub: `Posesión${dur}`, tone: 'neutral' };
    if (ev.kind === 'rebote') return { title: `${team}: ${ev.detail || label}`, sub: label, tone: 'neutral' };
    return { title: ev.detail || label, sub: `${label} · ${team}${dur}`, tone: 'neutral' };
  }
  return { title: ev.label, sub: '', tone: 'neutral' };
}

function drawScoreboard(doc: PdfDoc, match: Match, homeName: string, awayName: string) {
  const x = MARGIN;
  const y = doc.y;
  const w = doc.contentW;
  const h = 68;
  const cx = x + w / 2;
  doc.rect(x, y, w, h, C.arena, undefined, 0, 6);
  doc.circle(x + 16, y + 20, 3.2, C.teamHomeArena);
  doc.circle(x + w - 16, y + 20, 3.2, C.teamAwayArena);
  const teamMaxW = (w - 150) / 2;
  doc.text(x + 24, y + 12, doc.ellipsize(homeName, teamMaxW, 15, 'display'), { font: 'display', size: 15, color: C.arenaInk });
  doc.text(x + w - 24, y + 12, doc.ellipsize(awayName, teamMaxW, 15, 'display'), {
    font: 'display',
    size: 15,
    color: C.arenaInk,
    align: 'right',
  });
  doc.text(x + 24, y + 29, `Local, ${match.teams.home.short}`, { font: 'bodyMedium', size: 6.5, color: C.arena2Ink });
  doc.text(x + w - 24, y + 29, `Visitante, ${match.teams.away.short}`, {
    font: 'bodyMedium',
    size: 6.5,
    color: C.arena2Ink,
    align: 'right',
  });
  doc.text(cx - 16, y + 8, String(match.finalScore.home), { font: 'displayBold', size: 34, color: C.white, align: 'right' });
  doc.text(cx + 16, y + 8, String(match.finalScore.away), { font: 'displayBold', size: 34, color: C.white });
  doc.text(cx, y + 17, '–', { font: 'displaySemi', size: 22, color: C.arena2Ink, align: 'center' });
  doc.text(cx, y + 48, 'Final', { font: 'bodySemi', size: 7, color: C.arena2Ink, align: 'center' });
  doc.y += h + 14;
}

function drawDualKpiGrid(
  doc: PdfDoc,
  items: Array<{ label: string; home: string; away: string; homePct: number | null; awayPct: number | null; sub: string }>,
  y: number,
) {
  const cols = items.length;
  const w = doc.contentW / cols;
  const h = 62;
  doc.line(MARGIN, y, MARGIN + doc.contentW, y, C.ink, 1.5);
  doc.line(MARGIN, y + h, MARGIN + doc.contentW, y + h, C.rule, 0.8);
  for (let i = 1; i < cols; i++) doc.line(MARGIN + i * w, y, MARGIN + i * w, y + h, C.rule, 0.6);
  items.forEach((k, i) => {
    const x = MARGIN + i * w + (i === 0 ? 0 : 8);
    const cw = w - (i === 0 ? 8 : 14);
    doc.text(x, y + 5, k.label, { font: 'bodySemi', size: 6.4, color: C.ink3 });
    doc.text(x, y + 15, k.home, { font: 'displayBold', size: 17, color: C.home });
    doc.text(x + cw, y + 15, k.away, { font: 'displayBold', size: 17, color: C.away, align: 'right' });
    doc.rect(x, y + 38, cw, 2.5, C.paper2);
    if (k.homePct != null) doc.rect(x, y + 38, (Math.max(0, Math.min(100, k.homePct)) / 100) * cw, 2.5, C.home);
    doc.rect(x, y + 42, cw, 2.5, C.paper2);
    if (k.awayPct != null) doc.rect(x, y + 42, (Math.max(0, Math.min(100, k.awayPct)) / 100) * cw, 2.5, C.away);
    doc.text(x, y + 49, doc.ellipsize(k.sub, cw, 5.6, 'bodyMedium'), { font: 'bodyMedium', size: 5.6, color: C.ink3 });
  });
}

function drawKpiGrid(
  doc: PdfDoc,
  items: Array<{ label: string; value: string; sub?: string; accent?: boolean }>,
  y: number,
  opts: { height?: number; valueSize?: number } = {},
) {
  const cols = items.length;
  const w = doc.contentW / cols;
  const h = opts.height ?? 56;
  const vs = opts.valueSize ?? 14;
  doc.line(MARGIN, y, MARGIN + doc.contentW, y, C.ink, 1.5);
  doc.line(MARGIN, y + h, MARGIN + doc.contentW, y + h, C.rule, 0.8);
  for (let i = 1; i < cols; i++) doc.line(MARGIN + i * w, y, MARGIN + i * w, y + h, C.rule, 0.6);
  items.forEach((k, i) => {
    const x = MARGIN + i * w + (i === 0 ? 0 : 8);
    const cw = w - (i === 0 ? 8 : 14);
    doc.text(x, y + 5, k.label, { font: 'bodySemi', size: 6.2, color: C.ink3 });
    doc.text(x, y + 14, k.value, { font: 'displayBold', size: vs, color: k.accent ? C.brandInk : C.ink });
    if (k.sub) {
      const lines = doc.wrapText(k.sub, cw, 5.6, 'bodyMedium');
      lines.slice(0, 2).forEach((line, li) => {
        doc.text(x, y + 14 + vs + 2 + li * 7, line, { font: 'bodyMedium', size: 5.6, color: C.ink3 });
      });
    }
  });
}

function drawTeamLegend(doc: PdfDoc, match: Match, rightX: number, y: number) {
  const size = 7;
  const awayName = teamLabel(match, 'away');
  const homeName = teamLabel(match, 'home');
  let x = rightX;
  doc.text(x, y, awayName, { font: 'bodyMedium', size, color: C.ink2, align: 'right' });
  x -= doc.measure(awayName, size, 'bodyMedium') + 4;
  doc.circle(x, y + size * 0.55, 2.2, C.away);
  x -= 12;
  doc.text(x, y, homeName, { font: 'bodyMedium', size, color: C.ink2, align: 'right' });
  x -= doc.measure(homeName, size, 'bodyMedium') + 4;
  doc.circle(x, y + size * 0.55, 2.2, C.home);
}

function comparisonRows(
  h: TeamStats,
  a: TeamStats,
): Array<{ label: string; h: string; a: string; hn: number; an: number }> {
  return [
    { label: 'Puntos', h: String(h.points), a: String(a.points), hn: h.points, an: a.points },
    {
      label: 'Tiros de campo',
      h: `${h.fg.m}/${h.fg.a} (${fmtPct(h.fg.pct, 1)})`,
      a: `${a.fg.m}/${a.fg.a} (${fmtPct(a.fg.pct, 1)})`,
      hn: h.fg.pct ?? 0,
      an: a.fg.pct ?? 0,
    },
    {
      label: 'T2',
      h: `${h.two.m}/${h.two.a} (${fmtPct(h.two.pct, 1)})`,
      a: `${a.two.m}/${a.two.a} (${fmtPct(a.two.pct, 1)})`,
      hn: h.two.pct ?? 0,
      an: a.two.pct ?? 0,
    },
    {
      label: 'T3',
      h: `${h.three.m}/${h.three.a} (${fmtPct(h.three.pct, 1)})`,
      a: `${a.three.m}/${a.three.a} (${fmtPct(a.three.pct, 1)})`,
      hn: h.three.pct ?? 0,
      an: a.three.pct ?? 0,
    },
    {
      label: 'TL',
      h: `${h.ft.m}/${h.ft.a} (${fmtPct(h.ft.pct, 1)})`,
      a: `${a.ft.m}/${a.ft.a} (${fmtPct(a.ft.pct, 1)})`,
      hn: h.ft.pct ?? 0,
      an: a.ft.pct ?? 0,
    },
    { label: 'eFG%', h: fmtPct(h.efgPct, 1), a: fmtPct(a.efgPct, 1), hn: h.efgPct ?? 0, an: a.efgPct ?? 0 },
    { label: 'TS%', h: fmtPct(h.tsPct, 1), a: fmtPct(a.tsPct, 1), hn: h.tsPct ?? 0, an: a.tsPct ?? 0 },
    {
      label: 'Rebotes (O+D)',
      h: `${h.rebounds.total} (${h.rebounds.off}+${h.rebounds.def})`,
      a: `${a.rebounds.total} (${a.rebounds.off}+${a.rebounds.def})`,
      hn: h.rebounds.total,
      an: a.rebounds.total,
    },
    { label: 'Asistencias', h: String(h.assists), a: String(a.assists), hn: h.assists, an: a.assists },
    { label: 'Robos', h: String(h.steals), a: String(a.steals), hn: h.steals, an: a.steals },
    { label: 'Tapones', h: String(h.blocks), a: String(a.blocks), hn: h.blocks, an: a.blocks },
    { label: 'Pérdidas', h: String(h.turnovers), a: String(a.turnovers), hn: h.turnovers, an: a.turnovers },
    { label: 'Faltas', h: String(h.fouls), a: String(a.fouls), hn: h.fouls, an: a.fouls },
    { label: 'Posesiones', h: h.possessions.toFixed(1), a: a.possessions.toFixed(1), hn: h.possessions, an: a.possessions },
    {
      label: 'Rating ofensivo',
      h: h.ortg?.toFixed(1) ?? '–',
      a: a.ortg?.toFixed(1) ?? '–',
      hn: h.ortg ?? 0,
      an: a.ortg ?? 0,
    },
    {
      label: 'Rating defensivo',
      h: h.drtg?.toFixed(1) ?? '–',
      a: a.drtg?.toFixed(1) ?? '–',
      hn: h.drtg ?? 0,
      an: a.drtg ?? 0,
    },
    { label: 'PPP', h: h.ppp?.toFixed(2) ?? '–', a: a.ppp?.toFixed(2) ?? '–', hn: h.ppp ?? 0, an: a.ppp ?? 0 },
    { label: 'xFG%', h: fmtPct(h.xfg, 1), a: fmtPct(a.xfg, 1), hn: h.xfg ?? 0, an: a.xfg ?? 0 },
    {
      label: 'Puntos sobre lo esperado',
      h: signed(+h.pointsAboveExpected.toFixed(1)),
      a: signed(+a.pointsAboveExpected.toFixed(1)),
      hn: Math.abs(h.pointsAboveExpected),
      an: Math.abs(a.pointsAboveExpected),
    },
  ];
}

function drawComparisonTable(
  doc: PdfDoc,
  rows: Array<{ label: string; h: string; a: string; hn: number; an: number }>,
  homeShort: string,
  awayShort: string,
) {
  const x0 = MARGIN;
  const totalW = doc.contentW;
  const leftW = totalW * 0.38;
  const centerW = totalW * 0.24;
  const rightW = totalW - leftW - centerW;
  const drawHeader = () => {
    const y = doc.y;
    doc.text(x0 + leftW - 2, y, homeShort, { font: 'bodySemi', size: 6.8, color: C.ink3, align: 'right' });
    doc.text(x0 + leftW + centerW / 2, y, 'Métrica', { font: 'bodySemi', size: 6.8, color: C.ink3, align: 'center' });
    doc.text(x0 + leftW + centerW + 2, y, awayShort, { font: 'bodySemi', size: 6.8, color: C.ink3 });
    doc.y += 12;
    doc.line(x0, doc.y, x0 + totalW, doc.y, C.ink, 1.5);
    doc.y += 4;
  };
  drawHeader();
  const rowH = 19;
  for (const row of rows) {
    if (doc.y + rowH > PAGE_H - MARGIN - FOOTER_H) {
      doc.addPage();
      drawHeader();
    }
    const y = doc.y;
    const max = Math.max(row.hn, row.an, 1e-6);
    doc.text(x0 + leftW - 2, y + 1, row.h, { font: 'bodySemi', size: 8, color: C.ink, align: 'right' });
    const homeTrackW = leftW - 4;
    doc.rect(x0 + 2, y + 12, homeTrackW, 2.5, C.paper2);
    const homeFillW = Math.max(0, Math.min(1, row.hn / max)) * homeTrackW;
    if (homeFillW > 0) doc.rect(x0 + 2 + homeTrackW - homeFillW, y + 12, homeFillW, 2.5, C.home);
    doc.text(x0 + leftW + centerW / 2, y + 1, row.label, { font: 'bodySemi', size: 7.5, color: C.ink2, align: 'center' });
    doc.text(x0 + leftW + centerW + 2, y + 1, row.a, { font: 'bodySemi', size: 8, color: C.ink });
    const awayTrackX = x0 + leftW + centerW + 2;
    const awayTrackW = rightW - 4;
    doc.rect(awayTrackX, y + 12, awayTrackW, 2.5, C.paper2);
    const awayFillW = Math.max(0, Math.min(1, row.an / max)) * awayTrackW;
    if (awayFillW > 0) doc.rect(awayTrackX, y + 12, awayFillW, 2.5, C.away);
    doc.line(x0, y + rowH, x0 + totalW, y + rowH, C.rule, 0.6);
    doc.y += rowH;
  }
  doc.y += 8;
}

function quarterTotals(quarters: QuarterStats[]) {
  const sum = (side: Side) => {
    const rows = quarters.map((q) => q[side]);
    const fgM = rows.reduce((x, r) => x + r.fg.m, 0);
    const fgA = rows.reduce((x, r) => x + r.fg.a, 0);
    const t3M = rows.reduce((x, r) => x + r.three.m, 0);
    const t3A = rows.reduce((x, r) => x + r.three.a, 0);
    const ftM = rows.reduce((x, r) => x + r.ft.m, 0);
    const ftA = rows.reduce((x, r) => x + r.ft.a, 0);
    return {
      points: rows.reduce((x, r) => x + r.points, 0),
      fg: `${fgM}/${fgA}`,
      three: `${t3M}/${t3A}`,
      ft: `${ftM}/${ftA}`,
      rebounds: rows.reduce((x, r) => x + r.rebounds, 0),
      assists: rows.reduce((x, r) => x + r.assists, 0),
      turnovers: rows.reduce((x, r) => x + r.turnovers, 0),
      fouls: rows.reduce((x, r) => x + r.fouls, 0),
    };
  };
  return { home: sum('home'), away: sum('away') };
}

function drawQuarterTable(doc: PdfDoc, quarters: QuarterStats[], match: Match) {
  const totals = quarterTotals(quarters);
  const rows: TableRow[] = [];
  for (const q of quarters) {
    (['home', 'away'] as Side[]).forEach((side, i) => {
      const r = q[side];
      rows.push({
        groupStart: i === 0,
        cells: [
          { text: i === 0 ? `Q${q.q}` : '', font: 'display', size: 9, color: C.ink },
          { text: match.teams[side].short, prefix: 'team', team: side, font: 'bodySemi', size: 7.5 },
          { text: String(r.points), align: 'right', font: 'bodyBold', size: 7.5 },
          { text: `${r.fg.m}/${r.fg.a}`, align: 'right', font: 'body', size: 7.5 },
          { text: `${r.three.m}/${r.three.a}`, align: 'right', font: 'body', size: 7.5 },
          { text: `${r.ft.m}/${r.ft.a}`, align: 'right', font: 'body', size: 7.5 },
          { text: String(r.rebounds), align: 'right', font: 'body', size: 7.5 },
          { text: String(r.assists), align: 'right', font: 'body', size: 7.5 },
          { text: String(r.turnovers), align: 'right', font: 'body', size: 7.5 },
          { text: String(r.fouls), align: 'right', font: 'body', size: 7.5 },
        ],
      });
    });
  }
  (['home', 'away'] as Side[]).forEach((side, i) => {
    const t = totals[side];
    rows.push({
      total: true,
      cells: [
        { text: i === 0 ? 'Total' : '', font: 'display', size: 9, color: C.ink },
        { text: match.teams[side].short, prefix: 'team', team: side, font: 'bodySemi', size: 7.5 },
        { text: String(t.points), align: 'right', font: 'bodyBold', size: 7.5 },
        { text: t.fg, align: 'right', font: 'bodySemi', size: 7.5 },
        { text: t.three, align: 'right', font: 'bodySemi', size: 7.5 },
        { text: t.ft, align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(t.rebounds), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(t.assists), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(t.turnovers), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(t.fouls), align: 'right', font: 'bodySemi', size: 7.5 },
      ],
    });
  });
  doc.table(
    ['Cuarto', 'Equipo', 'PTS', 'TC', 'T3', 'TL', 'REB', 'AST', 'PER', 'FP'],
    rows,
    [46, 90, 42, 52, 52, 52, 42, 42, 42, 42],
    {
      align: ['left', 'left', 'right', 'right', 'right', 'right', 'right', 'right', 'right', 'right'],
      fontSize: 7.5,
      headerSize: 6.2,
      rowH: 14,
      after: 8,
    },
  );
}

function drawBoxScore(
  doc: PdfDoc,
  match: Match,
  players: PlayerStats[],
  teamStats: { home: TeamStats; away: TeamStats },
) {
  const headers = ['Jugador', 'MIN', 'PTS', 'TC', 'T3', 'TL', 'TC%', 'REB', 'AST', 'ROB', 'TAP', 'PER', 'FP', '±'];
  const widths = [138, 30, 26, 34, 34, 34, 30, 26, 26, 26, 26, 26, 26, 26];
  const aligns: Align[] = [
    'left',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
    'right',
  ];
  for (const side of ['home', 'away'] as Side[]) {
    const teamPlayers = players
      .filter((p) => p.team === side)
      .sort((x, y) => y.points - x.points || y.rebounds.total - x.rebounds.total || x.name.localeCompare(y.name));
    doc.ensure(72);
    const y = doc.y;
    doc.circle(MARGIN + 3, y + 6, 3, side === 'home' ? C.home : C.away);
    doc.text(MARGIN + 10, y, teamLabel(match, side), {
      font: 'display',
      size: 12.5,
      color: side === 'home' ? C.home : C.away,
    });
    doc.text(PAGE_W - MARGIN, y + 3, side === 'home' ? 'Local' : 'Visitante', {
      font: 'bodyMedium',
      size: 6.5,
      color: C.ink3,
      align: 'right',
    });
    doc.y += 17;
    const rows: TableRow[] = teamPlayers.map((p) => ({
      cells: [
        {
          text: p.name,
          jersey: p.number ? String(p.number) : undefined,
          sub: [p.position, p.starter ? 'titular' : ''].filter(Boolean).join(', '),
          font: 'bodySemi',
          size: 7.5,
        },
        { text: formatMinutes(p.seconds), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.points), align: 'right', font: 'bodyBold', size: 7.5 },
        { text: `${p.fg.m}/${p.fg.a}`, align: 'right', font: 'body', size: 7.5 },
        { text: `${p.three.m}/${p.three.a}`, align: 'right', font: 'body', size: 7.5 },
        { text: `${p.ft.m}/${p.ft.a}`, align: 'right', font: 'body', size: 7.5 },
        { text: fmtPct(p.fg.pct, 0), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.rebounds.total), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.assists), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.steals), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.blocks), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.turnovers), align: 'right', font: 'body', size: 7.5 },
        { text: String(p.fouls), align: 'right', font: 'body', size: 7.5 },
        {
          text: signed(p.plusMinus),
          align: 'right',
          font: 'bodySemi',
          size: 7.5,
          color: p.plusMinus >= 0 ? C.made : C.miss,
        },
      ],
    }));
    const sum = (fn: (p: PlayerStats) => number) => teamPlayers.reduce((acc, p) => acc + fn(p), 0);
    const ts = teamStats[side];
    rows.push({
      total: true,
      cells: [
        { text: 'Total', font: 'bodySemi', size: 7.5 },
        { text: '—', align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.points)), align: 'right', font: 'bodyBold', size: 7.5 },
        { text: `${sum((p) => p.fg.m)}/${sum((p) => p.fg.a)}`, align: 'right', font: 'bodySemi', size: 7.5 },
        { text: `${sum((p) => p.three.m)}/${sum((p) => p.three.a)}`, align: 'right', font: 'bodySemi', size: 7.5 },
        { text: `${sum((p) => p.ft.m)}/${sum((p) => p.ft.a)}`, align: 'right', font: 'bodySemi', size: 7.5 },
        { text: fmtPct(ts.fg.pct, 0), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.rebounds.total)), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.assists)), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.steals)), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.blocks)), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.turnovers)), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: String(sum((p) => p.fouls)), align: 'right', font: 'bodySemi', size: 7.5 },
        { text: signed(match.finalScore[side] - match.finalScore[side === 'home' ? 'away' : 'home']), align: 'right', font: 'bodySemi', size: 7.5 },
      ],
    });
    doc.table(headers, rows, widths, { align: aligns, fontSize: 7.5, headerSize: 6.2, rowH: 19, after: 10 });
  }
  doc.paragraph(MARGIN, doc.y, '± es el diferencial de puntos mientras el jugador está en pista.', doc.contentW, {
    font: 'bodyMedium',
    size: 6.5,
    color: C.ink3,
  });
  doc.y += 10;
}

function drawShotList(
  doc: PdfDoc,
  match: Match,
  shots: ShotEvent[],
  idx: ReturnType<typeof playerIndex>,
  zones: ZoneStat[],
) {
  const zonePct = new Map<string, number | null>();
  for (const z of zones) zonePct.set(z.zone, z.pct);
  const rows: TableRow[] = shots.map((s) => ({
    cells: [
      { text: `Q${s.q}`, font: 'display', size: 8, color: C.ink3 },
      { text: formatClock(s.clock), font: 'bodyMedium', size: 7, color: C.ink3 },
      { text: match.teams[s.team].short, prefix: 'team', team: s.team, font: 'bodySemi', size: 7 },
      { text: idx.get(s.player)?.name ?? s.player, font: 'bodySemi', size: 7 },
      { text: s.shotType, font: 'body', size: 7 },
      {
        text: ZONE_LABELS[s.zone] ?? s.zone,
        prefix: 'zone',
        zoneColor: hex(zoneFillColor(zonePct.get(s.zone) ?? null)),
        font: 'body',
        size: 7,
      },
      {
        chip: { label: s.outcome === 'made' ? `+${s.points}` : 'Fallo', tone: s.outcome === 'made' ? 'made' : 'miss' },
        align: 'left',
      },
      { text: `${s.distanceM.toFixed(1)} m`, align: 'right', font: 'body', size: 7 },
      { text: `${Math.round(s.parabola.xfg * 100)}%`, align: 'right', font: 'body', size: 7, color: C.ink3 },
      { text: `${s.parabola.apexHeightM.toFixed(2)} m`, align: 'right', font: 'body', size: 7 },
      { text: `${s.parabola.entryAngleDeg.toFixed(0)}°`, align: 'right', font: 'body', size: 7 },
    ],
  }));
  doc.table(
    ['Q', 'Reloj', 'Eq.', 'Jugador', 'Tipo', 'Zona', 'Res.', 'Dist.', 'xFG', 'Apex', 'Ángulo'],
    rows,
    [22, 38, 28, 108, 28, 100, 38, 38, 32, 38, 36],
    {
      align: ['left', 'left', 'left', 'left', 'left', 'left', 'left', 'right', 'right', 'right', 'right'],
      fontSize: 7,
      headerSize: 6.2,
      rowH: 15,
      after: 12,
    },
  );
}

interface CourtView {
  x0: number;
  y0: number;
  scale: number;
}

function courtX(v: CourtView, x: number): number {
  return v.x0 + (x + COURT_HALF_WIDTH) * v.scale;
}

function courtY(v: CourtView, z: number): number {
  return v.y0 + z * v.scale;
}

function zArc(x: number): number {
  return HOOP_Z + Math.sqrt(Math.max(0, THREE_RADIUS * THREE_RADIUS - x * x));
}

function arcPoints(x0: number, x1: number, steps = 36): Array<[number, number]> {
  const pts: Array<[number, number]> = [];
  for (let i = 0; i <= steps; i++) {
    const x = x0 + ((x1 - x0) * i) / steps;
    pts.push([x, zArc(x)]);
  }
  return pts;
}

function zonePolygon(zone: string): Array<[number, number]> {
  const diag = THREE_RADIUS / Math.SQRT2;
  switch (zone) {
    case 'paint_center':
      return [
        [-PAINT_HALF, 0],
        [PAINT_HALF, 0],
        [PAINT_HALF, PAINT_LEN],
        [-PAINT_HALF, PAINT_LEN],
      ];
    case 'mid_center':
      return [[-PAINT_HALF, PAINT_LEN], ...arcPoints(-PAINT_HALF, PAINT_HALF), [PAINT_HALF, PAINT_LEN]];
    case 'wing_l_top':
      return [
        [-CORNER_X, 0],
        ...arcPoints(-CORNER_X, -diag),
        [-PAINT_HALF, HOOP_Z + PAINT_HALF],
        [-PAINT_HALF, 0],
      ];
    case 'wing_l_mid':
      return [[-diag, HOOP_Z + diag], ...arcPoints(-diag, -PAINT_HALF), [-PAINT_HALF, HOOP_Z + PAINT_HALF]];
    case 'corner_l':
      return [
        [-COURT_HALF_WIDTH, 0],
        [-CORNER_X, 0],
        [-CORNER_X, CORNER_Z],
        [-COURT_HALF_WIDTH, CORNER_Z],
      ];
    case 'three_l':
      return [
        [-COURT_HALF_WIDTH, CORNER_Z],
        ...arcPoints(-CORNER_X, -PAINT_HALF),
        [-PAINT_HALF, COURT_LENGTH],
        [-COURT_HALF_WIDTH, COURT_LENGTH],
      ];
    case 'three_c':
      return [...arcPoints(-PAINT_HALF, PAINT_HALF), [PAINT_HALF, COURT_LENGTH], [-PAINT_HALF, COURT_LENGTH]];
    case 'three_r':
      return [
        ...arcPoints(PAINT_HALF, CORNER_X),
        [COURT_HALF_WIDTH, CORNER_Z],
        [COURT_HALF_WIDTH, COURT_LENGTH],
        [PAINT_HALF, COURT_LENGTH],
      ];
    case 'wing_r_top':
      return [
        [CORNER_X, 0],
        ...arcPoints(CORNER_X, diag),
        [PAINT_HALF, HOOP_Z + PAINT_HALF],
        [PAINT_HALF, 0],
      ];
    case 'wing_r_mid':
      return [[diag, HOOP_Z + diag], ...arcPoints(diag, PAINT_HALF), [PAINT_HALF, HOOP_Z + PAINT_HALF]];
    default:
      return [];
  }
}

function drawZoneHeat(doc: PdfDoc, view: CourtView, stats: ZoneStat[], side: Side) {
  for (const z of stats) {
    if (z.attempted <= 0 || z.pct == null) continue;
    const poly = zonePolygon(z.zone);
    if (!poly.length) continue;
    const pts = poly.map(([x, zz]) => {
      const tx = side === 'away' ? -x : x;
      const tz = side === 'away' ? FULL_COURT_LENGTH - zz : zz;
      return [courtX(view, tx), courtY(view, tz)] as [number, number];
    });
    doc.polygon(pts, mix(C.paper2, hex(zoneFillColor(z.pct)), 0.47));
  }
}

function drawZoneLabels(doc: PdfDoc, view: CourtView, stats: ZoneStat[], side: Side) {
  for (const z of stats) {
    if (z.attempted <= 0 || z.pct == null) continue;
    const pos = COURT_ZONE_LABELS[z.zone];
    if (!pos) continue;
    const tx = side === 'away' ? -pos.x : pos.x;
    const tz = side === 'away' ? FULL_COURT_LENGTH - pos.z : pos.z;
    const px = courtX(view, tx);
    const py = courtY(view, tz);
    const pctText = `${Math.round(z.pct)}%`;
    const subText = `${z.made}/${z.attempted}`;
    const w1 = doc.measure(pctText, 8.5, 'displayBold');
    const w2 = doc.measure(subText, 5.5, 'bodySemi');
    const bw = Math.max(w1, w2) + 7;
    const bh = 17;
    const fill = hex(zoneFillColor(z.pct));
    const fg = hex(zoneTextColor(z.pct));
    const bx = Math.max(view.x0 + bw / 2 + 1, Math.min(view.x0 + 2 * COURT_HALF_WIDTH * view.scale - bw / 2 - 1, px));
    const by = Math.max(view.y0 + bh / 2 + 1, Math.min(view.y0 + FULL_COURT_LENGTH * view.scale - bh / 2 - 1, py));
    doc.rect(bx - bw / 2, by - bh / 2, bw, bh, fill, undefined, 0, 3);
    doc.text(bx, by - 8.2, pctText, { font: 'displayBold', size: 8.5, color: fg, align: 'center' });
    doc.text(bx, by + 0.6, subText, { font: 'bodySemi', size: 5.5, color: fg, align: 'center' });
  }
}

function drawShots(doc: PdfDoc, view: CourtView, shots: ShotEvent[]) {
  for (const s of shots) {
    const pos = shotDisplayPoint(s);
    const px = courtX(view, pos.x);
    const py = courtY(view, pos.z);
    if (s.outcome === 'made') {
      doc.circle(px, py, 2.6, C.made, C.white, 0.6);
    } else {
      doc.circle(px, py, 2.6, C.white, C.miss, 0.9);
      doc.line(px - 1.3, py - 1.3, px + 1.3, py + 1.3, C.miss, 0.8);
      doc.line(px + 1.3, py - 1.3, px - 1.3, py + 1.3, C.miss, 0.8);
    }
  }
}

function drawCourt(doc: PdfDoc, view: CourtView, shots: ShotEvent[], homeZones: ZoneStat[], awayZones: ZoneStat[]) {
  const { x0, y0, scale } = view;
  const X = (x: number) => x0 + (x + COURT_HALF_WIDTH) * scale;
  const Y = (z: number) => y0 + z * scale;
  const floor = C.paper2;
  const paint = mix(floor, C.ink, 0.07);
  doc.rect(X(-COURT_HALF_WIDTH), Y(0), 2 * COURT_HALF_WIDTH * scale, FULL_COURT_LENGTH * scale, floor);
  for (const end of [0, 1]) {
    const baseZ = end === 0 ? 0 : FULL_COURT_LENGTH;
    const dir = end === 0 ? 1 : -1;
    const za = baseZ;
    const zb = baseZ + dir * PAINT_LEN;
    doc.rect(X(-PAINT_HALF), Y(Math.min(za, zb)), 2 * PAINT_HALF * scale, Math.abs(zb - za) * scale, paint);
  }
  drawZoneHeat(doc, view, homeZones, 'home');
  drawZoneHeat(doc, view, awayZones, 'away');
  const lw = 0.9;
  doc.rect(X(-COURT_HALF_WIDTH), Y(0), 2 * COURT_HALF_WIDTH * scale, FULL_COURT_LENGTH * scale, undefined, C.ink, lw);
  doc.line(X(-COURT_HALF_WIDTH), Y(COURT_LENGTH), X(COURT_HALF_WIDTH), Y(COURT_LENGTH), C.ink, lw);
  doc.circle(X(0), Y(COURT_LENGTH), 1.8 * scale, undefined, C.ink, lw);
  for (const end of [0, 1]) {
    const baseZ = end === 0 ? 0 : FULL_COURT_LENGTH;
    const dir = end === 0 ? 1 : -1;
    const zAt = (o: number) => baseZ + dir * o;
    doc.rect(
      X(-PAINT_HALF),
      Y(Math.min(zAt(0), zAt(PAINT_LEN))),
      2 * PAINT_HALF * scale,
      PAINT_LEN * scale,
      undefined,
      C.ink,
      lw,
    );
    doc.circle(X(0), Y(zAt(PAINT_LEN)), 1.8 * scale, undefined, C.ink, lw);
    doc.line(X(-CORNER_X), Y(zAt(0)), X(-CORNER_X), Y(zAt(CORNER_Z)), C.ink, lw);
    doc.line(X(CORNER_X), Y(zAt(0)), X(CORNER_X), Y(zAt(CORNER_Z)), C.ink, lw);
    const arc: Array<[number, number]> = [];
    for (let i = 0; i <= 48; i++) {
      const x = -CORNER_X + (2 * CORNER_X * i) / 48;
      const z = zAt(HOOP_Z + Math.sqrt(Math.max(0, THREE_RADIUS * THREE_RADIUS - x * x)));
      arc.push([X(x), Y(z)]);
    }
    doc.polyline(arc, C.ink, lw);
    const ra: Array<[number, number]> = [];
    for (let i = 0; i <= 20; i++) {
      const x = -1.25 + (2.5 * i) / 20;
      const z = zAt(HOOP_Z + Math.sqrt(Math.max(0, 1.25 * 1.25 - x * x)));
      ra.push([X(x), Y(z)]);
    }
    doc.polyline(ra, C.ink, 0.8);
    doc.line(X(-0.9), Y(zAt(1.2)), X(0.9), Y(zAt(1.2)), C.ink3, 1.1);
    doc.circle(X(HOOP_X), Y(zAt(HOOP_Z)), RIM_RADIUS_M * scale, undefined, C.rim, 1.2);
  }
  drawZoneLabels(doc, view, homeZones, 'home');
  drawZoneLabels(doc, view, awayZones, 'away');
  drawShots(doc, view, shots);
}

function drawCourtCard(
  doc: PdfDoc,
  x: number,
  y: number,
  w: number,
  shots: ShotEvent[],
  homeZones: ZoneStat[],
  awayZones: ZoneStat[],
): number {
  const pad = 8;
  const scale = (w - 2 * pad) / (2 * COURT_HALF_WIDTH);
  const courtH = FULL_COURT_LENGTH * scale;
  const cardH = courtH + 2 * pad;
  doc.rect(x, y, w, cardH, C.surface, C.rule, 0.8, 3);
  const view: CourtView = { x0: x + pad, y0: y + pad, scale };
  drawCourt(doc, view, shots, homeZones, awayZones);
  return cardH;
}

function drawCourtLegend(doc: PdfDoc, x: number, y: number, match: Match) {
  const size = 6.5;
  let cx = x;
  doc.circle(cx + 2.5, y + 3.5, 2.5, C.made, C.white, 0.5);
  doc.text(cx + 8, y, 'Anotado', { font: 'bodyMedium', size, color: C.ink2 });
  cx += 8 + doc.measure('Anotado', size, 'bodyMedium') + 12;
  doc.circle(cx + 2.5, y + 3.5, 2.5, C.white, C.miss, 0.8);
  doc.line(cx + 1.2, y + 2.2, cx + 3.8, y + 4.8, C.miss, 0.7);
  doc.line(cx + 3.8, y + 2.2, cx + 1.2, y + 4.8, C.miss, 0.7);
  doc.text(cx + 8, y, 'Fallado', { font: 'bodyMedium', size, color: C.ink2 });
  const y2 = y + 12;
  let cx2 = x;
  doc.circle(cx2 + 2.5, y2 + 3.5, 2.5, C.home);
  doc.text(cx2 + 8, y2, `Aro ${match.teams.home.short}`, { font: 'bodyMedium', size, color: C.ink2 });
  cx2 += 8 + doc.measure(`Aro ${match.teams.home.short}`, size, 'bodyMedium') + 12;
  doc.circle(cx2 + 2.5, y2 + 3.5, 2.5, C.away);
  doc.text(cx2 + 8, y2, `Aro ${match.teams.away.short}`, { font: 'bodyMedium', size, color: C.ink2 });
}

function drawProfile(
  doc: PdfDoc,
  x: number,
  y: number,
  w: number,
  profile: ReturnType<typeof computeShotProfile>,
): number {
  let cy = y;
  for (const row of profile) {
    doc.text(x, cy, row.label, { font: 'bodySemi', size: 7.5, color: C.ink });
    doc.text(x + w, cy + 0.5, `${row.made}/${row.attempts}, ${fmtPct(row.pct, 0)}`, {
      font: 'bodyMedium',
      size: 6.8,
      color: C.ink3,
      align: 'right',
    });
    const trackY = cy + 12;
    doc.rect(x, trackY, w, 4, C.paper2);
    if (row.pct != null && row.pct > 0) {
      const fillW = (Math.max(0, Math.min(100, row.pct)) / 100) * w;
      doc.rect(x, trackY, fillW, 4, row.pct >= 50 ? C.made : C.miss);
    }
    if (row.xfg != null) {
      const mx = x + (Math.max(0, Math.min(100, row.xfg)) / 100) * w;
      doc.line(mx, trackY - 3, mx, trackY + 7, C.ink2, 1.5);
    }
    cy += 26;
  }
  return cy;
}

function drawQuarterHeading(doc: PdfDoc, q: number, count: number, cont: boolean) {
  doc.ensure(64);
  doc.text(MARGIN, doc.y, `${q}º cuarto${cont ? ' (cont.)' : ''}`, {
    font: 'display',
    size: 14,
    color: C.ink,
    tracking: 0.1,
  });
  doc.text(PAGE_W - MARGIN, doc.y + 4, `${count} acciones`, {
    font: 'bodyMedium',
    size: 7,
    color: C.ink3,
    align: 'right',
  });
  doc.y += 17;
  doc.line(MARGIN, doc.y, PAGE_W - MARGIN, doc.y, C.ink, 1.5);
  doc.y += 6;
}

function drawPlayRow(
  doc: PdfDoc,
  ev: MatchEvent,
  d: { title: string; sub: string; tone: 'made' | 'miss' | 'neutral' },
  rowH: number,
  titleLines: string[],
  subLines: string[],
) {
  const y = doc.y;
  doc.text(MARGIN, y + 2, formatClock(ev.clock), { font: 'bodyMedium', size: 7, color: C.ink3 });
  const markX = MARGIN + 38;
  const markY = y + 7;
  if (d.tone === 'made') {
    doc.circle(markX, markY, 2.6, C.made);
  } else if (d.tone === 'miss') {
    doc.circle(markX, markY, 2.6, C.white, C.miss, 0.9);
    doc.line(markX - 1.3, markY - 1.3, markX + 1.3, markY + 1.3, C.miss, 0.8);
    doc.line(markX + 1.3, markY - 1.3, markX - 1.3, markY + 1.3, C.miss, 0.8);
  } else {
    doc.circle(markX, markY, 2.2, C.rule2);
  }
  const teamSide = 'team' in ev ? ev.team : null;
  if (teamSide) doc.circle(MARGIN + 48, markY, 2.2, teamSide === 'home' ? C.home : C.away);
  const mainX = MARGIN + 56;
  titleLines.forEach((line, i) => doc.text(mainX, y + 1 + i * 9.5, line, { font: 'bodySemi', size: 8, color: C.ink }));
  const subTop = y + 1 + titleLines.length * 9.5;
  subLines.forEach((line, i) =>
    doc.text(mainX, subTop + i * 8.2, line, { font: 'bodyMedium', size: 6.8, color: C.ink3 }),
  );
  const chipsRight = PAGE_W - MARGIN - 42;
  let chipX = chipsRight;
  if (ev.type === 'shot') {
    const resultLabel = ev.outcome === 'made' ? `+${ev.points}` : 'Fallo';
    const resultTone: ChipTone = ev.outcome === 'made' ? 'made' : 'miss';
    const w = drawChip(doc, chipX, y + 2, resultLabel, resultTone, C.paper, 'right');
    chipX -= w + 4;
    const flag = ev.flags.clutch
      ? { label: 'Clutch', tone: 'brand' as ChipTone }
      : ev.flags.fastBreak
        ? { label: 'Transición', tone: 'neutral' as ChipTone }
        : ev.flags.secondChance
          ? { label: '2ª op.', tone: 'neutral' as ChipTone }
          : null;
    if (flag) drawChip(doc, chipX, y + 2, flag.label, flag.tone, C.paper, 'right');
  } else if (ev.type === 'action') {
    const label = ACTION_KIND_LABELS[ev.kind] ?? ev.kind;
    const tone: ChipTone = ev.kind === 'bloqueo_directo' ? 'gold' : ev.kind === 'ataque' ? 'brand' : 'neutral';
    drawChip(doc, chipX, y + 2, label, tone, C.paper, 'right');
  }
  doc.text(PAGE_W - MARGIN, y + 1, `${ev.scoreAfter.home}–${ev.scoreAfter.away}`, {
    font: 'display',
    size: 10,
    color: C.ink,
    align: 'right',
  });
  doc.line(MARGIN, y + rowH, PAGE_W - MARGIN, y + rowH, C.rule, 0.6);
}

export interface PdfExport {
  filename: string;
  content: Uint8Array;
}

export function buildMatchReportPdf(
  match: Match,
  events: readonly MatchEvent[],
  meta?: MatchMeta,
): PdfExport {
  const doc = new PdfDoc('Informe de partido');
  const shots = events.filter(isShot);
  const teamStats = computeBothTeamStats(events);
  const players = computePlayerStats(events, match);
  const quarters = computeQuarterStats(events, match.quarters);
  const zones = computeZoneStats(shots);
  const profile = computeShotProfile(shots);
  const streaks = computeStreaks(events, match);
  const idx = playerIndex(match);
  const homeName = teamLabel(match, 'home');
  const awayName = teamLabel(match, 'away');
  const dateStr = dateLabel(match);
  const h = teamStats.home;
  const a = teamStats.away;

  // ── Page 1: cover, scoreboard, KPIs, quarters, keys, top players ─────────
  const reportTitle = `${homeName} vs ${awayName}`;
  const reportTitleSize = fitFontSize(doc, reportTitle, doc.contentW, 'displayBold', 26, 16, 0.2);
  doc.text(MARGIN, doc.y, reportTitle, {
    font: 'displayBold',
    size: reportTitleSize,
    color: C.ink,
    tracking: 0.2,
  });
  doc.y += reportTitleSize + 5;
  const metaLine = [match.competition, dateStr, match.venue].filter(Boolean).join(' · ');
  doc.text(MARGIN, doc.y, doc.ellipsize(metaLine, doc.contentW, 8.5, 'bodyMedium'), {
    font: 'bodyMedium',
    size: 8.5,
    color: C.ink3,
  });
  doc.y += 16;

  drawScoreboard(doc, match, homeName, awayName);

  drawDualKpiGrid(
    doc,
    [
      {
        label: 'TC%',
        home: fmtPct(h.fg.pct, 1),
        away: fmtPct(a.fg.pct, 1),
        homePct: h.fg.pct,
        awayPct: a.fg.pct,
        sub: `${h.fg.m}/${h.fg.a} y ${a.fg.m}/${a.fg.a}`,
      },
      {
        label: 'T2%',
        home: fmtPct(h.two.pct, 1),
        away: fmtPct(a.two.pct, 1),
        homePct: h.two.pct,
        awayPct: a.two.pct,
        sub: `${h.two.m}/${h.two.a} y ${a.two.m}/${a.two.a}`,
      },
      {
        label: 'T3%',
        home: fmtPct(h.three.pct, 1),
        away: fmtPct(a.three.pct, 1),
        homePct: h.three.pct,
        awayPct: a.three.pct,
        sub: `${h.three.m}/${h.three.a} y ${a.three.m}/${a.three.a}`,
      },
      {
        label: 'TL%',
        home: fmtPct(h.ft.pct, 1),
        away: fmtPct(a.ft.pct, 1),
        homePct: h.ft.pct,
        awayPct: a.ft.pct,
        sub: `${h.ft.m}/${h.ft.a} y ${a.ft.m}/${a.ft.a}`,
      },
      {
        label: 'eFG%',
        home: fmtPct(h.efgPct, 1),
        away: fmtPct(a.efgPct, 1),
        homePct: h.efgPct,
        awayPct: a.efgPct,
        sub: 'Tiro de campo efectivo',
      },
      {
        label: 'TS%',
        home: fmtPct(h.tsPct, 1),
        away: fmtPct(a.tsPct, 1),
        homePct: h.tsPct,
        awayPct: a.tsPct,
        sub: 'Tiro verdadero',
      },
    ],
    doc.y,
  );
  doc.y += 62 + 12;

  doc.ensure(80);
  doc.sectionTitle('Parciales por cuarto', `${shots.length} tiros · ${events.length} eventos`);
  const quarterRows: TableRow[] = quarters.map((q) => ({
    cells: [
      { text: `Q${q.q}`, font: 'display', size: 9, color: C.ink },
      { text: String(q.home.points), align: 'right', font: 'bodySemi', size: 8, color: C.home },
      { text: String(q.away.points), align: 'right', font: 'bodySemi', size: 8, color: C.away },
    ],
  }));
  quarterRows.push({
    total: true,
    cells: [
      { text: 'Total', font: 'display', size: 9, color: C.ink },
      { text: String(match.finalScore.home), align: 'right', font: 'bodyBold', size: 8, color: C.home },
      { text: String(match.finalScore.away), align: 'right', font: 'bodyBold', size: 8, color: C.away },
    ],
  });
  doc.table(['Cuarto', homeName, awayName], quarterRows, [140, 187, 188], {
    align: ['left', 'right', 'right'],
    fontSize: 8,
    rowH: 15,
    after: 10,
  });

  doc.ensure(100);
  doc.sectionTitle('Claves del partido');
  const maxRun = streaks.maxRun;
  const bestStreak = (['home', 'away'] as Side[])
    .map((side) => ({ side, streak: streaks.teamMakeStreaks[side] }))
    .filter((x) => x.streak)
    .sort((x, y) => (y.streak?.count ?? 0) - (x.streak?.count ?? 0))[0];
  const longestDrought = streaks.droughts[0];
  const homeBig = streaks.biggestLead.home;
  const awayBig = streaks.biggestLead.away;
  const bigSide: Side = homeBig.lead >= awayBig.lead ? 'home' : 'away';
  const big = bigSide === 'home' ? homeBig : awayBig;
  const keys: Array<{ label: string; value: string; sub?: string; accent?: boolean }> = [
    {
      label: 'Mayor racha (parcial)',
      value: maxRun ? `${maxRun.points}-0` : '–',
      sub: maxRun
        ? `${teamLabel(match, maxRun.team)}, Q${maxRun.q}, ${formatClock(maxRun.startClock)}–${formatClock(maxRun.endClock)}`
        : '',
      accent: true,
    },
    {
      label: 'Mayor ventaja',
      value: `+${big.lead}`,
      sub: `${match.teams[bigSide].short}, Q${big.q} (${big.score.home}–${big.score.away})`,
    },
    {
      label: 'Cambios de liderato',
      value: String(streaks.leadChanges.length),
      sub: `${streaks.ties} empates durante el partido`,
    },
    {
      label: 'Mejor racha de aciertos',
      value: bestStreak?.streak ? `${bestStreak.streak.count} seguidos` : '–',
      sub: bestStreak?.streak ? `${match.teams[bestStreak.side].short}, Q${bestStreak.streak.q}` : '',
    },
    {
      label: 'Sequía más larga',
      value: longestDrought ? formatMinutes(longestDrought.durationS) : '–',
      sub: longestDrought ? `${match.teams[longestDrought.team].short} sin anotar, Q${longestDrought.q}` : '',
    },
    {
      label: "Clutch (últimos 5')",
      value: `${streaks.clutch.home.fgm}/${streaks.clutch.home.fga} y ${streaks.clutch.away.fgm}/${streaks.clutch.away.fga}`,
      sub: `${match.teams.home.short} ${fmtPct(streaks.clutch.home.pct, 0)}, ${match.teams.away.short} ${fmtPct(streaks.clutch.away.pct, 0)}`,
    },
  ];
  drawKpiGrid(doc, keys, doc.y, { height: 56, valueSize: 14 });
  doc.y += 56 + 12;

  doc.ensure(80);
  doc.sectionTitle('Mejores jugadores', 'Top 5 por equipo según puntos');
  const topPlayers = (['home', 'away'] as Side[]).flatMap((side) =>
    players
      .filter((p) => p.team === side)
      .sort((x, y) => y.points - x.points || y.rebounds.total - x.rebounds.total)
      .slice(0, 5),
  );
  const topRows: TableRow[] = topPlayers.map((p) => ({
    cells: [
      { text: match.teams[p.team].short, prefix: 'team', team: p.team, font: 'bodySemi', size: 7.5 },
      { text: p.name, jersey: p.number ? String(p.number) : undefined, font: 'bodySemi', size: 7.5 },
      { text: String(p.points), align: 'right', font: 'bodyBold', size: 7.5 },
      { text: `${p.fg.m}/${p.fg.a}`, align: 'right', font: 'body', size: 7.5 },
      { text: `${p.three.m}/${p.three.a}`, align: 'right', font: 'body', size: 7.5 },
      { text: `${p.ft.m}/${p.ft.a}`, align: 'right', font: 'body', size: 7.5 },
      { text: String(p.rebounds.total), align: 'right', font: 'body', size: 7.5 },
      { text: String(p.assists), align: 'right', font: 'body', size: 7.5 },
      { text: String(p.steals), align: 'right', font: 'body', size: 7.5 },
      { text: String(p.blocks), align: 'right', font: 'body', size: 7.5 },
      {
        text: signed(p.plusMinus),
        align: 'right',
        font: 'bodySemi',
        size: 7.5,
        color: p.plusMinus >= 0 ? C.made : C.miss,
      },
    ],
  }));
  doc.table(
    ['Equipo', 'Jugador', 'PTS', 'TC', 'T3', 'TL', 'REB', 'AST', 'ROB', 'TAP', '±'],
    topRows,
    [42, 150, 34, 40, 40, 40, 34, 34, 34, 34, 34],
    {
      align: ['left', 'left', 'right', 'right', 'right', 'right', 'right', 'right', 'right', 'right', 'right'],
      fontSize: 7.5,
      rowH: 15,
      after: 8,
    },
  );

  // ── Page 2: team comparison + quarter breakdown ──────────────────────────
  doc.addPage();
  const cmpTitleY = doc.y;
  doc.sectionTitle('Comparativa de equipos');
  drawTeamLegend(doc, match, PAGE_W - MARGIN, cmpTitleY + 5);
  drawComparisonTable(doc, comparisonRows(h, a), match.teams.home.short, match.teams.away.short);

  doc.ensure(80);
  doc.sectionTitle('Por cuarto', 'Parciales y estadísticas por periodo');
  drawQuarterTable(doc, quarters, match);

  // ── Page 3: shot chart + zones + profile ─────────────────────────────────
  doc.addPage();
  doc.sectionTitle('Mapa de tiro', 'Pista completa 15 × 28 m · cada equipo en su aro');
  const leftW = 250;
  const gap = 14;
  const rightX = MARGIN + leftW + gap;
  const rightW = doc.contentW - leftW - gap;
  const mapTop = doc.y;
  const homeZones = computeZoneStats(shots.filter((s) => s.team === 'home'));
  const awayZones = computeZoneStats(shots.filter((s) => s.team === 'away'));
  const cardH = drawCourtCard(doc, MARGIN, mapTop, leftW, shots, homeZones, awayZones);
  drawCourtLegend(doc, MARGIN, mapTop + cardH + 6, match);
  const leftBottom = mapTop + cardH + 6 + 24;

  let ry = doc.subTitle(rightX, mapTop, rightW, 'Porcentaje por zona', `${shots.length} tiros`);
  doc.y = ry;
  const zoneRows: TableRow[] = zones
    .filter((z) => z.attempted > 0)
    .sort((x, y) => y.attempted - x.attempted)
    .map((z) => ({
      cells: [
        { text: z.label, prefix: 'zone', zoneColor: hex(zoneFillColor(z.pct)), font: 'bodySemi', size: 7 },
        { text: `${z.made}/${z.attempted}`, align: 'right', font: 'body', size: 7 },
        { text: fmtPct(z.pct, 0), align: 'right', font: 'bodyBold', size: 7 },
        { text: fmtPct(z.xfg, 0), align: 'right', font: 'body', size: 7, color: C.ink3 },
        {
          text: signed(+z.aboveExpected.toFixed(1)),
          align: 'right',
          font: 'bodySemi',
          size: 7,
          color: z.aboveExpected >= 0 ? C.made : C.miss,
        },
      ],
    }));
  if (zoneRows.length) {
    doc.table(['Zona', 'TCA', 'TC%', 'xFG%', '+/-'], zoneRows, [95, 38, 38, 38, 40], {
      x0: rightX,
      maxWidth: rightW,
      align: ['left', 'right', 'right', 'right', 'right'],
      fontSize: 7,
      headerSize: 6.2,
      rowH: 14,
      after: 12,
    });
  } else {
    doc.text(rightX, doc.y, 'Sin tiros.', { font: 'bodyMedium', size: 7, color: C.ink3 });
    doc.y += 16;
  }
  ry = doc.subTitle(rightX, doc.y, rightW, 'Perfil de tiro', 'TC real vs esperado');
  ry = drawProfile(doc, rightX, ry, rightW, profile);
  ry = doc.paragraph(
    rightX,
    ry + 2,
    'La marca vertical indica el porcentaje esperado (xFG) según zona y tipo de tiro.',
    rightW,
    { font: 'bodyMedium', size: 6.5, color: C.ink3, lineHeight: 1.35 },
  );
  const playTypes = computePlayTypeStats(shots);
  if (playTypes.length) {
    ry = doc.subTitle(rightX, ry + 8, rightW, 'Tipo de jugada', 'Tiros de campo');
    doc.y = ry;
    doc.table(
      ['Jugada', 'Frec.', 'TCA', 'TC%', 'PPP'],
      playTypes.map((pt) => ({
        cells: [
          { text: pt.playType, font: 'bodySemi', size: 7 },
          { text: `${pt.frequency.toFixed(0)}%`, align: 'right', font: 'body', size: 7 },
          { text: `${pt.made}/${pt.attempts}`, align: 'right', font: 'body', size: 7 },
          { text: fmtPct(pt.pct, 0), align: 'right', font: 'bodyBold', size: 7 },
          { text: pt.ppp?.toFixed(2) ?? '–', align: 'right', font: 'body', size: 7 },
        ],
      })),
      [95, 38, 38, 38, 40],
      {
        x0: rightX,
        maxWidth: rightW,
        align: ['left', 'right', 'right', 'right', 'right'],
        fontSize: 7,
        headerSize: 6.2,
        rowH: 14,
        after: 8,
      },
    );
    ry = doc.y;
  }
  doc.y = Math.max(leftBottom, ry) + 8;

  // ── Page 4: box score ────────────────────────────────────────────────────
  doc.addPage();
  doc.sectionTitle('Box score', 'Minutos, anotación, rebotes y ±');
  drawBoxScore(doc, match, players, teamStats);

  // ── Page 5+: full shot list + notes ──────────────────────────────────────
  doc.addPage();
  doc.sectionTitle('Listado completo de tiros', `${shots.length} tiros`);
  drawShotList(doc, match, shots, idx, zones);

  doc.ensure(60);
  doc.sectionTitle('Notas');
  const baseNotes = meta?.notes?.length
    ? meta.notes
    : [
        'Solo se infieren tiros a partir del vuelo del balón y su geometría respecto al aro calibrado.',
        'El equipo, el jugador, el tipo de jugada y los tiros libres se asignan en la revisión.',
      ];
  const notes = [
    ...baseNotes,
    meta?.partial ? 'Datos parciales: el análisis del partido aún no ha terminado.' : '',
    meta?.downscaled && meta.workSize
      ? `Vídeo original ${meta.video.width}×${meta.video.height}; analizado a ${meta.workSize.width}×${meta.workSize.height} para acelerar el proceso.`
      : '',
    `Generado por ShotCoach el ${new Date().toLocaleDateString('es-ES')}.`,
  ].filter(Boolean);
  notes.forEach((note) => {
    doc.ensure(16);
    doc.circle(MARGIN + 2, doc.y + 3.5, 1.2, C.brand);
    doc.y =
      doc.paragraph(MARGIN + 8, doc.y, note, doc.contentW - 8, {
        font: 'bodyMedium',
        size: 7.2,
        color: C.ink3,
        lineHeight: 1.4,
      }) + 3;
  });

  return {
    filename: `${slugFor(match)}-informe.pdf`,
    content: doc.finish(`ShotCoach · ${homeName} vs ${awayName} · ${dateStr}`),
  };
}

export function buildActionsPdf(
  match: Match,
  events: readonly MatchEvent[],
  title?: string,
  meta?: MatchMeta,
): PdfExport {
  const doc = new PdfDoc('Play by play');
  const homeName = teamLabel(match, 'home');
  const awayName = teamLabel(match, 'away');
  const dateStr = dateLabel(match);
  const actionsTitle = title || `${homeName} vs ${awayName}`;
  const actionsTitleSize = fitFontSize(doc, actionsTitle, doc.contentW, 'displayBold', 24, 15, 0.2);
  doc.text(MARGIN, doc.y, actionsTitle, {
    font: 'displayBold',
    size: actionsTitleSize,
    color: C.ink,
    tracking: 0.2,
  });
  doc.y += actionsTitleSize + 5;
  const metaLine = [match.competition, dateStr, match.venue].filter(Boolean).join(' · ');
  doc.text(MARGIN, doc.y, doc.ellipsize(metaLine, doc.contentW, 8.5, 'bodyMedium'), {
    font: 'bodyMedium',
    size: 8.5,
    color: C.ink3,
  });
  doc.y += 15;
  doc.text(MARGIN, doc.y, `${events.length} acciones`, { font: 'bodySemi', size: 8.5, color: C.ink });
  const qCount = new Set(events.map((e) => e.q)).size;
  doc.text(PAGE_W - MARGIN, doc.y + 0.5, `${qCount} ${qCount === 1 ? 'cuarto' : 'cuartos'}`, {
    font: 'bodyMedium',
    size: 7.2,
    color: C.ink3,
    align: 'right',
  });
  doc.y += 14;
  doc.line(MARGIN, doc.y, PAGE_W - MARGIN, doc.y, C.ink, 1.5);
  doc.y += 12;

  if (events.length === 0) {
    doc.text(MARGIN, doc.y, 'Sin acciones con estos filtros.', { font: 'bodyMedium', size: 8, color: C.ink3 });
    doc.y += 16;
  } else {
    const byQuarter = new Map<number, MatchEvent[]>();
    for (const ev of events) {
      const list = byQuarter.get(ev.q) ?? [];
      list.push(ev);
      byQuarter.set(ev.q, list);
    }
    const qs = [...byQuarter.keys()].sort((a, b) => a - b);
    for (const q of qs) {
      const list = byQuarter.get(q)!;
      drawQuarterHeading(doc, q, list.length, false);
      for (const ev of list) {
        const d = eventLine(ev, match);
        const mainW = doc.contentW - 56 - 110;
        const titleLines = doc.wrapText(d.title, mainW, 8, 'bodySemi');
        const subLines = d.sub ? doc.wrapText(d.sub, mainW, 6.8, 'bodyMedium') : [];
        const rowH = Math.max(20, 6 + titleLines.length * 9.5 + subLines.length * 8.2 + 5);
        if (doc.y + rowH > PAGE_H - MARGIN - FOOTER_H) {
          doc.addPage();
          drawQuarterHeading(doc, q, list.length, true);
        }
        drawPlayRow(doc, ev, d, rowH, titleLines, subLines);
        doc.y += rowH;
      }
      doc.y += 8;
    }
  }

  if (meta?.partial) {
    doc.ensure(20);
    doc.paragraph(
      MARGIN,
      doc.y + 4,
      'Datos parciales: el análisis del partido aún no ha terminado.',
      doc.contentW,
      { font: 'bodyMedium', size: 7.2, color: C.ink3 },
    );
    doc.y += 16;
  }

  return {
    filename: `${slugFor(match)}-acciones.pdf`,
    content: doc.finish(`ShotCoach · ${homeName} vs ${awayName} · ${dateStr}`),
  };
}
