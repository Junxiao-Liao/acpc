import { type Fields, firstNumber, firstText, record } from './values'

export type ToolImage = {
  mimeType: string
  data: string
  uri?: string
  width?: number
  height?: number
}

const SHOWN_TYPES = new Set(['image/png', 'image/jpeg', 'image/webp', 'image/gif'])
const PLACES = ['content', 'result', 'output', 'resource'] as const
const MOST_IMAGES = 8
const COMPARED_START = 64

function imageOf(fields: Fields): ToolImage | undefined {
  const source = record(fields.source) ?? fields
  const mimeType = firstText(source.mimeType, source.mime_type, source.media_type)?.toLowerCase()
  const data = firstText(source.data)
  if (mimeType === undefined || data === undefined || !SHOWN_TYPES.has(mimeType)) return undefined
  const more = record(fields._meta)
  return {
    mimeType,
    data,
    uri: firstText(fields.uri),
    width: firstNumber(fields.width, more?.width),
    height: firstNumber(fields.height, more?.height),
  }
}

function imagesInside(value: unknown): ToolImage[] {
  if (Array.isArray(value)) return value.flatMap(imagesInside)
  const fields = record(value)
  if (fields === null) return []
  if (fields.type !== 'image') return PLACES.flatMap((place) => imagesInside(fields[place]))
  const image = imageOf(fields)
  return image === undefined ? [] : [image]
}

export const identityOf = ({ mimeType, data, uri }: ToolImage): string =>
  [mimeType, uri ?? data.slice(0, COMPARED_START), data.length].join(' ')

const distinctImages = (images: readonly ToolImage[]): ToolImage[] =>
  [...new Map(images.map((image) => [identityOf(image), image])).values()].slice(0, MOST_IMAGES)

export function imagesAfter(
  previous: readonly ToolImage[],
  places: readonly unknown[],
): readonly ToolImage[] {
  const found = distinctImages(places.flatMap(imagesInside))
  return found.length === 0 ? previous : found
}

export const imagesWith = (previous: readonly ToolImage[], added: unknown): readonly ToolImage[] =>
  distinctImages([...previous, ...imagesInside(added)])
