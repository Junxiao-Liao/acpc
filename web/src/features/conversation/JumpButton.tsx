import { ArrowDown } from 'lucide-react'

import { IconButton } from '../../interface/actions/IconButton'

export function JumpButton({ label, go }: { label: string; go: () => void }) {
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-3 flex justify-center">
      <IconButton
        icon={ArrowDown}
        label={label}
        variant="secondary"
        round
        onClick={go}
        className="pointer-events-auto shadow-float"
      />
    </div>
  )
}
