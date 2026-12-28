import { useEffect, useState } from 'react';

let worker: Worker | undefined;
let idle: number | undefined;
let queue = Promise.resolve();
const maxBytes = 16 * 1024 * 1024;

function dispose() {
  worker?.terminate();
  worker = undefined;
}

// 一个工作线程一次只处理一张，避免几十个头像同时创建 WASM 堆。
function decode(bytes: ArrayBuffer, signal: AbortSignal) {
  const task = queue.then(async () => {
    signal.throwIfAborted();
    // 正式阅读页只允许同源的工作线程，必须用随应用打包的独立脚本。
    const { default: Decoder } = await import('./heif.worker?worker');
    signal.throwIfAborted();
    clearTimeout(idle);
    const thread = worker ??= new Decoder();
    try {
      return await new Promise<Blob>((resolve, reject) => {
        const fail = () => {
          clearTimeout(timeout);
          dispose();
          reject(new Error('图片解码失败'));
        };
        const timeout = window.setTimeout(fail, 15000);
        thread.onerror = thread.onmessageerror = fail;
        thread.onmessage = (event: MessageEvent<Blob | null>) => {
          if (!event.data) return fail();
          clearTimeout(timeout);
          resolve(event.data);
        };
        thread.postMessage(bytes, [bytes]);
      });
    } finally {
      thread.onmessage = thread.onerror = thread.onmessageerror = null;
      idle = window.setTimeout(dispose, 30000);
    }
  });
  queue = task.then(() => {}, () => {});
  return task;
}

async function readImage(url: string, signal: AbortSignal) {
  const response = await fetch(url, { credentials: 'omit', referrerPolicy: 'no-referrer', signal });
  if (!response.ok || Number(response.headers.get('content-length')) > maxBytes) {
    throw new Error('无法获取图片');
  }
  const data = await response.blob();
  if (data.size > maxBytes || !data.size) throw new Error('无效图片');
  // 服务端可能按设备返回不同的编码。以文件头为准，也兼容不带扩展名的图片。
  const header = await data.slice(4, 12).text();
  if (/^ftyp(hei[cx]|hev[cx]|mif1|msf1)/.test(header)) {
    return decode(await data.arrayBuffer(), signal);
  }
  if (/^image\/(jpeg|png|gif|webp|avif|bmp)$/i.test(data.type)) return data;
  throw new Error('未知图片格式');
}

// 阅读页的 img-src 支持 data:。仅对已验证的本地图片字节做编码。
function imageSource(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

interface Loaded { url: string; src?: string }

export function useCommentImage(url: string) {
  const [retry, setRetry] = useState('');
  const [loaded, setLoaded] = useState<Loaded>();
  const convert = !!url && (/\.(heic|heif)(?:[?#]|$)/i.test(url) || retry === url);

  useEffect(() => {
    // 关闭预览或切换图片时释放上一次原图的引用。
    setLoaded(undefined);
    if (!convert) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), 30000);
    let active = true;
    readImage(url, controller.signal).then(imageSource).then((src) => {
      if (active) setLoaded({ url, src });
    }).catch(() => {
      if (active) setLoaded({ url });
    }).finally(() => clearTimeout(timer));
    return () => {
      active = false;
      clearTimeout(timer);
      controller.abort();
    };
  }, [url, convert]);

  const result = loaded?.url === url ? loaded : undefined;
  return {
    src: convert ? result?.src : url,
    failed: convert && !!result && !result.src,
    onError: () => {
      if (!convert) setRetry(url);
      else setLoaded({ url });
    },
  };
}
