import { type FormEvent, useId, useState } from 'react'

import { SignInSteps } from '../../features/sign-in/SignInSteps'
import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import { failureWithReason } from '../catalog/api'
import type { HarnessSignIn, modelSettingsApi } from './api'
import { useSignIn } from './useSignIn'

const TEXT = STRINGS.administration.models

type SignInProps = {
  api: ReturnType<typeof modelSettingsApi>
  harness: string
  signIn: HarnessSignIn
  shared: boolean
  onClose: () => void
}

function SignInAttempt({
  api,
  harness,
  signIn,
  shared,
  onClose,
  onAgain,
}: SignInProps & { onAgain: () => void }) {
  const form = useId()
  const { status, answer } = useSignIn(api, harness, signIn.id, onClose)
  const [code, setCode] = useState('')
  const [problem, setProblem] = useState<string>()
  const [sending, setSending] = useState(false)
  const takesCode = signIn.takes_answer && status.state === 'awaiting_user'
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    setProblem(undefined)
    setSending(true)
    try {
      await answer(code.trim())
    } catch (error) {
      setProblem(failureWithReason(TEXT.codeNotSent, error))
    } finally {
      setSending(false)
    }
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.signInTo(signIn.name)}
      description={shared ? TEXT.sharingWarning : TEXT.keySafety}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          {takesCode && (
            <Button type="submit" form={form} variant="primary" working={sending}>
              {TEXT.sendCode}
            </Button>
          )}
          {status.state === 'failed' && (
            <Button variant="primary" onClick={onAgain}>
              {STRINGS.common.actions.retry}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <SignInSteps
          status={status}
          waiting={signIn.takes_answer ? TEXT.waitingForCode : TEXT.waitingForYou}
        />
        {takesCode && (
          <form id={form} onSubmit={(event) => void submit(event)}>
            <TextField
              label={TEXT.codeFromPage}
              required
              autoComplete="off"
              spellCheck={false}
              value={code}
              error={problem}
              onChange={(event) => setCode(event.currentTarget.value)}
              className="font-mono"
            />
          </form>
        )}
      </div>
    </Dialog>
  )
}

export function SignInDialog(props: SignInProps) {
  const [attempt, setAttempt] = useState(0)
  return <SignInAttempt key={attempt} {...props} onAgain={() => setAttempt((last) => last + 1)} />
}
