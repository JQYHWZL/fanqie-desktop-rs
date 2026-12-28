import createHeif from 'libheif-js/libheif-wasm/libheif-bundle.mjs';

// 一个工作线程串行复用解码器。库与 WASM 都随客户端分发，不依赖远程脚本。
const decoder = new (createHeif().HeifDecoder)();

async function convert(bytes: ArrayBuffer) {
  const frames = decoder.decode(new Uint8Array(bytes));
  try {
    const image = frames.find((f) => f.is_primary()) ?? frames[0];
    if (!image) throw new Error('无可用图片');
    const w = image.get_width();
    const h = image.get_height();
    if (w < 1 || h < 1 || w * h > 24_000_000 || Math.max(w, h) > 16384) {
      throw new Error('图片尺寸超限');
    }
    const canvas = new OffscreenCanvas(w, h);
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('无法创建画布');
    const pixels = await new Promise<ImageData | null>((done) => {
      image.display(ctx.createImageData(w, h), done);
    });
    if (!pixels) throw new Error('图片解码失败');
    ctx.putImageData(pixels, 0, 0);
    return await canvas.convertToBlob({ type: 'image/png' });
  } finally {
    frames.forEach((frame) => frame.free());
  }
}

self.onmessage = async (event: MessageEvent<ArrayBuffer>) => {
  try {
    self.postMessage(await convert(event.data));
  } catch {
    self.postMessage(null);
  }
};
