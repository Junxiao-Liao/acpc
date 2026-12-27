export function BrandMark({ size = 24 }: { size?: number }) {
  return (
    <svg
      viewBox="0 0 512 512"
      width={size}
      height={size}
      aria-hidden="true"
      focusable="false"
      className="shrink-0 rounded-[18.75%]"
    >
      <rect width="512" height="512" fill="#1a5b4e" />
      <g fill="none" strokeWidth="64">
        <path d="M0 96h72c80 0 80 80 160 80h280" stroke="#d0912a" />
        <path d="M0 256h512" stroke="#f6f0e5" />
        <path d="M0 416h72c80 0 80-80 160-80h280" stroke="#d4552d" />
      </g>
      <rect
        x="4"
        y="4"
        width="504"
        height="504"
        rx="92"
        fill="none"
        stroke="#fff"
        strokeOpacity=".1"
        strokeWidth="8"
      />
    </svg>
  )
}
