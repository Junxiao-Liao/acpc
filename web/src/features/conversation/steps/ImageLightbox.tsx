import { ChevronLeft, ChevronRight, Download } from 'lucide-react'
import { useEffect, useState } from 'react'

import { Button } from '../../../interface/actions/Button'
import { CopyButton } from '../../../interface/actions/CopyButton'
import { IconButton } from '../../../interface/actions/IconButton'
import { Dialog } from '../../../interface/overlays/Dialog'
import { saveFile } from '../../../interface/saveFile'
import { joinParts, STRINGS } from '../../../strings'
import type { ToolImage } from '../timeline/toolImages'
import { fileNameOf, imageAddress, imageBlob, pngOf } from './imageFiles'

const STEPS: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1 }

type Size = { width: number; height: number }

export function ImageLightbox({
  images,
  index,
  onIndexChange,
  onClose,
}: {
  images: readonly ToolImage[]
  index: number
  onIndexChange: (index: number) => void
  onClose: () => void
}) {
  const [sizes, setSizes] = useState<Record<number, Size>>({})
  const image = images[index]
  const count = images.length
  const several = count > 1
  const step = (by: number) => onIndexChange((index + by + count) % count)
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const by = STEPS[event.key]
      if (by !== undefined && count > 1) onIndexChange((index + by + count) % count)
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [index, count, onIndexChange])
  const name = fileNameOf(image) ?? STRINGS.steps.image(index + 1)
  const size = sizes[index]
  const details = joinParts([
    size === undefined ? '' : STRINGS.steps.imageSize(size.width, size.height),
    several ? STRINGS.steps.planProgress(index + 1, count) : '',
  ])
  return (
    <Dialog
      open
      onClose={onClose}
      title={name}
      description={details === '' ? undefined : details}
      width="picture"
      footer={
        <>
          {several && (
            <div className="mr-auto flex gap-1">
              <IconButton
                icon={ChevronLeft}
                label={STRINGS.steps.previousImage}
                onClick={() => step(-1)}
              />
              <IconButton
                icon={ChevronRight}
                label={STRINGS.steps.nextImage}
                onClick={() => step(1)}
              />
            </div>
          )}
          <CopyButton withText text={{ png: () => pngOf(image) }} />
          <Button
            size="small"
            variant="ghost"
            icon={Download}
            onClick={() => saveFile(name, imageBlob(image), image.mimeType)}
          >
            {STRINGS.steps.downloadImage}
          </Button>
        </>
      }
    >
      <img
        key={index}
        src={imageAddress(image)}
        alt={name}
        onLoad={({ currentTarget: { naturalWidth, naturalHeight } }) =>
          setSizes((known) => ({
            ...known,
            [index]: { width: naturalWidth, height: naturalHeight },
          }))
        }
        className="mx-auto max-h-[calc(100dvh-14rem)] max-w-full object-contain"
      />
    </Dialog>
  )
}
