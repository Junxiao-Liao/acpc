import { useState } from 'react'

import { STRINGS } from '../../../strings'
import { identityOf, type ToolImage } from '../timeline/toolImages'
import { ImageLightbox } from './ImageLightbox'
import { fileNameOf, imageAddress } from './imageFiles'

export function ImagePreviewStrip({ images }: { images: readonly ToolImage[] }) {
  const [shown, setShown] = useState<number | null>(null)
  return (
    <>
      <ul className="flex flex-wrap gap-2 pt-1 pb-2">
        {images.map((image, index) => {
          const name = fileNameOf(image) ?? STRINGS.steps.image(index + 1)
          return (
            <li key={identityOf(image)}>
              <button
                type="button"
                aria-label={STRINGS.steps.openImage(name)}
                onClick={() => setShown(index)}
                className="block overflow-hidden rounded-control border border-border bg-surface transition-colors hover:border-border-strong"
              >
                <img
                  src={imageAddress(image)}
                  alt=""
                  className="h-28 min-w-11 max-w-56 object-contain"
                />
              </button>
            </li>
          )
        })}
      </ul>
      {shown !== null && shown < images.length && (
        <ImageLightbox
          images={images}
          index={shown}
          onIndexChange={setShown}
          onClose={() => setShown(null)}
        />
      )}
    </>
  )
}
