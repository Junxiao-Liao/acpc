import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import { HostedError } from '../catalog/api'
import type { Identity } from '../types'

const failureWithReason = (failure: string, error: unknown): string =>
  error instanceof HostedError && error.reason !== null
    ? STRINGS.errors.because(failure, error.reason)
    : failure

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
