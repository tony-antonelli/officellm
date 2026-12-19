const KEEP = 150 * 1024;
const WIDE = 1280;

export const dataUrl = (b: Blob) => new Promise<string>((resolve, reject) => {
  const r = new FileReader();
  r.onload = () => resolve(String(r.result));
  r.onerror = () => reject(r.error);
  r.readAsDataURL(b);
});

function pixels(url: string) {
  return new Promise<HTMLImageElement>((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('image'));
    img.src = url;
  });
}

export async function shrink(blob: Blob): Promise<string> {
  if (blob.size <= KEEP) return dataUrl(blob);
  const url = URL.createObjectURL(blob);
  try {
    const img = await pixels(url);
    const k = Math.min(1, WIDE / (img.naturalWidth || WIDE));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round((img.naturalWidth || WIDE) * k));
    canvas.height = Math.max(1, Math.round((img.naturalHeight || WIDE) * k));
    const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    const px = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
    let clear = false;
    for (let i = 3; i < px.length; i += 64) if (px[i] < 250) { clear = true; break; }
    return clear ? canvas.toDataURL('image/png') : canvas.toDataURL('image/jpeg', 0.8);
  } finally {
    URL.revokeObjectURL(url);
  }
}
