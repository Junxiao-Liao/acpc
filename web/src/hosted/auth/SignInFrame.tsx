import type { ReactNode } from 'react'

import { BrandMark } from '../../features/frame/BrandMark'

export function SignInFrame({ title, children }: { title?: string; children?: ReactNode }) {
  return (
    <main className="flex h-dvh justify-center overflow-y-auto bg-canvas px-5 py-10">
      <div className="my-auto w-full max-w-sm pb-[8vh]">
        <div className="mb-8 flex flex-col items-center gap-5">
          <BrandMark size={52} />
          {title !== undefined && (
            <h1 className="text-title font-semibold tracking-tight">{title}</h1>
          )}
        </div>
        {children}
      </div>
    </main>
  )
}
