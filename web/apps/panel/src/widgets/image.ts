// The image widget loads only what the PC serves (a path on the same origin) or an inline image. A public URL would be a new
// outbound connection from the phone, which PRIVACY.md would have to list, so it is refused here.
export function imageSrc(v: unknown): string | null {
  if (typeof v !== 'string') return null;
  const s = v.trim();
  if (/^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/.test(s)) return s;
  if (/^\/(?!\/)[\w./%~-]*$/.test(s) && !s.includes('..')) return s;
  return null;
}
