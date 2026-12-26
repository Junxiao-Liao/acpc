import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import { failureWithReason, HostedError } from '../catalog/api'
import type { Identity } from '../types'

export function workspaceActionFailure(
  error: unknown,
  fallback: string,
  signal: AbortSignal,
  setIdentity: (identity: Identity | null) => void,
  setCatalogNotice: Dispatch<SetStateAction<string | null>>,
) {
  if (signal.aborted) return
  if (error instanceof HostedError && error.status === 401) {
    setIdentity(null)
    return
  }
  if (error instanceof HostedError && error.status === 404)
    setCatalogNotice(STRINGS.works.hostedWorkspace.featureUnavailable)
  else setCatalogNotice(failureWithReason(fallback, error))
}
