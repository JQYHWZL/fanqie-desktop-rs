import { useState } from 'react';
import { Image } from 'antd';
import { UserOutlined } from '@ant-design/icons';
import type { ParaComment } from '@/types';
import { useCommentImage } from './useCommentImage';

type Picture = ParaComment['images'][number];
const IMAGE_BOX = 200;
// 加载期间保留原来的尺寸和组内序号，不触发浏览器的破图占位。
const EMPTY = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';

export function CommentAvatar({ url }: { url: string }) {
  const avatar = useCommentImage(url);
  return avatar.src
    ? <img className="cmt-avatar" src={avatar.src} referrerPolicy="no-referrer" alt="" onError={avatar.onError} />
    : <span className="cmt-avatar cmt-avatar-empty"><UserOutlined /></span>;
}

function PictureItem({ image, selected }: { image: Picture; selected: boolean }) {
  const { thumb, url, width, height } = image;
  const small = useCommentImage(thumb || url);
  // 只取当前预览的原图。缩略图失效时也尝试原图，原图未就绪时继续显示缩略图。
  const full = useCommentImage((selected || small.failed) && url !== (thumb || url) ? url : '');
  const scale = width && height ? Math.min(1, IMAGE_BOX / width, IMAGE_BOX / height) : 0;
  const src = small.src || (small.failed && full.src) || EMPTY;
  const failed = small.failed && (!url || url === thumb || full.failed);
  return (
    <Image
      className="cmt-image"
      src={src}
      preview={{ src: full.src || src }}
      width={scale ? Math.round(width * scale) : undefined}
      height={scale ? Math.round(height * scale) : undefined}
      referrerPolicy="no-referrer"
      alt={failed ? '图片暂时无法显示' : ''}
      onError={small.failed ? full.onError : small.onError}
    />
  );
}

export function CommentImages({ images }: { images: Picture[] }) {
  const [selected, setSelected] = useState(-1);
  if (!images?.length) return null;
  return (
    <div className="cmt-images">
      <Image.PreviewGroup preview={{
        onVisibleChange: (open, _prev, index) => setSelected(open ? index : -1),
        onChange: (index) => setSelected(index),
      }}>
        {images.map((image, i) => (
          <PictureItem key={image.url + i} image={image} selected={selected === i} />
        ))}
      </Image.PreviewGroup>
    </div>
  );
}
