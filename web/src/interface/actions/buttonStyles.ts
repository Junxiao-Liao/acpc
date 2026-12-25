export const BUTTON_BASE =
  'inline-flex shrink-0 select-none items-center justify-center whitespace-nowrap rounded-control font-medium transition-colors disabled:opacity-50'

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger'

export const BUTTON_VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-accent text-on-accent enabled:hover:bg-accent-hover',
  secondary: 'border border-border-strong bg-surface text-text enabled:hover:bg-surface-hover',
  ghost: 'text-text-secondary enabled:hover:bg-surface-hover enabled:hover:text-text',
  danger: 'bg-danger text-on-danger enabled:hover:opacity-90',
}

export const BUTTON_SIZES = {
  small: 'h-8 gap-1.5 px-2.5 text-meta touch:h-11 touch:px-3.5',
  medium: 'h-9 gap-2 px-3.5 text-interface touch:h-11',
}
