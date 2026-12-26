import type { ReactNode } from 'react'

import { BrandMark } from '../../features/frame/BrandMark'

export function SignInFrame({
  title,
  detail,
  children,
}: {
  title?: string
  detail?: string
  children?: ReactNode
}) {
  return (
    <main className="flex h-dvh justify-center overflow-y-auto bg-canvas px-5 py-10">
      <div className="my-auto w-full max-w-84 pb-[10vh]">
        <div className="mb-8 flex flex-col items-center text-center">
          <BrandMark size={52} />
          {title !== undefined && (
            <h1 className="mt-6 text-[1.625rem]/8 font-semibold tracking-tight text-balance">
              {title}
            </h1>
          )}
          {detail !== undefined && (
            <p className="mt-2 text-text-secondary wrap-anywhere">{detail}</p>
          )}
        </div>
        {children}
      </div>
    </main>
  )
}
