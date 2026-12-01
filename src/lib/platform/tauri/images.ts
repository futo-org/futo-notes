import { convertFileSrc } from '@tauri-apps/api/core';
import { readFile } from '@tauri-apps/plugin-fs';
import { IMAGE_EXTENSIONS } from '@futo-notes/editor';

import { validateImageExtension } from '$shared/media/imageFiles';

import type { PickedImage, PlatformFS } from '../types';
import { invoke } from './invoke';
import { invokeVaultCommand } from './vaultCommands';

type TauriImages = Pick<
  PlatformFS,
  | 'saveImageBytes'
  | 'saveImagePath'
  | 'getImageUrl'
  | 'getImageReferenceUrl'
  | 'pickImages'
  | 'pasteClipboardImage'
>;

/** Which vault image to show, as `image_commands::VaultImage` takes it: a note's Markdown
 *  reference (decoded by Rust's rule) or a file's own vault-relative name, taken literally. */
type VaultImage = { reference: string } | { path: string };

const IMAGE_MIME_TYPES: Record<string, string> = {
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  png: 'image/png',
  gif: 'image/gif',
  webp: 'image/webp',
  svg: 'image/svg+xml',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  avif: 'image/avif',
  heic: 'image/heic',
};

async function pickImagePaths(options: { filterName: string }, limit: number): Promise<string[]> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  const picked = await open({
    multiple: limit > 1,
    filters: [{ name: options.filterName, extensions: [...IMAGE_EXTENSIONS] }],
  });
  return typeof picked === 'string' ? [picked] : (picked ?? []);
}

export function imageMimeForExtension(extension: string): string {
  return IMAGE_MIME_TYPES[extension.toLowerCase()] ?? 'image/png';
}

async function canDecodeImageUrl(url: string): Promise<boolean> {
  if (typeof Image !== 'function') return false;

  try {
    const image = new Image();
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve();
      image.onerror = () => reject(new Error('asset decode failed'));
      image.src = url;
    });
    return image.naturalWidth > 0;
  } catch {
    return false;
  }
}

function extensionOf(path: string): string {
  const basename = path.split(/[\\/]/).pop() ?? '';
  const dot = basename.lastIndexOf('.');
  return dot > 0 ? basename.slice(dot + 1) : 'jpg';
}

/**
 * A loadable URL for a vault image. Rust says where the file is (a regular file inside the
 * vault, joined with this platform's separators) and the asset protocol serves it, unless
 * this file's asset URL cannot be decoded — a vault outside the protocol's scope (a Windows
 * network share, a Linux folder outside $HOME), or a webview that paints it blank — when
 * Rust reads the bytes from the file it checked. Decided per file: one vault can hold both.
 */
async function vaultImageUrl(image: VaultImage): Promise<string> {
  const path = await invoke<string>('fs_image_path', { image });
  const assetUrl = convertFileSrc(path);
  if (await canDecodeImageUrl(assetUrl)) return assetUrl;

  const bytes = await invoke<ArrayBuffer>('fs_read_image', { image });
  return URL.createObjectURL(
    new Blob([new Uint8Array(bytes)], { type: imageMimeForExtension(extensionOf(path)) }),
  );
}

export function createTauriImages(): TauriImages {
  // Rust names and writes it, as it does a note, so a vault that refuses the
  // write is marked unusable. The bytes travel as the raw IPC body.
  function saveImageBytes(data: ArrayBuffer, extension: string): Promise<string> {
    return invokeVaultCommand<string>('fs_save_image', data, {
      headers: { 'image-extension': extension },
    });
  }

  return {
    saveImageBytes,

    getImageUrl: (path) => vaultImageUrl({ path }),

    getImageReferenceUrl: (reference) => vaultImageUrl({ reference }),

    async saveImagePath(sourcePath) {
      const extension = validateImageExtension(extensionOf(sourcePath));
      const bytes = await readFile(sourcePath);
      return saveImageBytes(
        bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
        extension,
      );
    },

    pasteClipboardImage() {
      return invokeVaultCommand<string>('fs_paste_clipboard_image');
    },

    async pickImages(options) {
      const limit = Math.max(1, options.limit ?? 1);
      const paths = options.paths ? [...options.paths] : await pickImagePaths(options, limit);
      const images: PickedImage[] = [];
      for (const path of paths.slice(0, limit)) {
        const extension = validateImageExtension(extensionOf(path));
        const bytes = await readFile(path);
        images.push({
          bytes: bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
          extension,
        });
      }
      return images;
    },
  };
}
