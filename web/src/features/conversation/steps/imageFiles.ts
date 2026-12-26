import type { ToolImage } from '../timeline/toolImages'

export const imageAddress = ({ mimeType, data }: ToolImage): string =>
  `data:${mimeType};base64,${data}`

export function fileNameOf({ uri }: ToolImage): string | undefined {
  const name = uri?.split(/[?#]/, 1)[0].split('/').at(-1)
  if (name === undefined || name === '') return undefined
  try {
    return decodeURIComponent(name)
  } catch {
    return name
  }
}

export const imageBlob = ({ mimeType, data }: ToolImage): Blob =>
  new Blob([Uint8Array.from(atob(data), (byte) => byte.charCodeAt(0))], { type: mimeType })

export async function pngOf(image: ToolImage): Promise<Blob> {
  if (image.mimeType === 'image/png') return imageBlob(image)
  const picture = await createImageBitmap(imageBlob(image))
  const canvas = new OffscreenCanvas(picture.width, picture.height)
  canvas.getContext('2d')?.drawImage(picture, 0, 0)
  return canvas.convertToBlob({ type: 'image/png' })
}
