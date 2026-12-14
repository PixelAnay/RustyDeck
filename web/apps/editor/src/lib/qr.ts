// Client-side QR encoding. The `qrcode-generator` package (MIT) is imported on demand, so it ships as its own
// chunk and loads only when a pairing dialog opens. The result is one SVG path of unit squares.

export interface QrCode {
  /** Modules per side, without the quiet zone. */
  size: number;
  /** SVG path data in module units: one `M x y h1 v1 h-1 z` per dark module. */
  path: string;
}

export async function encodeQr(text: string): Promise<QrCode> {
  const { default: qrcode } = await import('qrcode-generator');
  // Level M tolerates a smudged screen and keeps the code small enough to scan from a desk.
  const qr = qrcode(0, 'M');
  qr.addData(text);
  qr.make();
  const size = qr.getModuleCount();
  const parts: string[] = [];
  for (let row = 0; row < size; row++) {
    for (let col = 0; col < size; col++) {
      if (qr.isDark(row, col)) parts.push(`M${col} ${row}h1v1h-1z`);
    }
  }
  return { size, path: parts.join('') };
}
