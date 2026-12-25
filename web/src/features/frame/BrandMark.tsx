export function BrandMark({ size = 24 }: { size?: number }) {
  return (
    <svg
      viewBox="0 0 512 512"
      width={size}
      height={size}
      aria-hidden="true"
      focusable="false"
      className="shrink-0"
    >
      <rect x="32" y="32" width="448" height="448" rx="96" fill="#164e43" />
      <path
        d="M150 340 L206 172 L222 172 L278 340 L258 340 L246 298 L182 298 L170 340 Z M189 280 L239 280 L214 198 Z"
        fill="#f6f0e5"
      />
      <path d="M296 340 L296 172 L312 172 L312 340 Z" fill="#f6f0e5" />
      <path
        d="M340 296 Q340 236 396 236 Q416 236 430 248 L420 262 Q410 254 396 254 Q358 254 358 296 Q358 338 396 338 Q410 338 420 330 L430 344 Q416 356 396 356 Q340 356 340 296 Z"
        fill="#f6f0e5"
      />
      <circle cx="386" cy="172" r="16" fill="#c98a2e" />
    </svg>
  )
}
