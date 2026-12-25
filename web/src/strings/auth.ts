export const AUTH_STRINGS = {
  signIn: 'Sign in to acpc',
  checkEmail: 'Check your email',
  codeSentTo: (email: string) => `The code went to ${email}`,
  emailAddress: 'Email address',
  sendCode: 'Send code',
  verificationCode: 'Verification code',
  verifyCode: 'Continue',
  resendCode: 'Send again',
  resendIn: (seconds: number) => `Send again in ${seconds}s`,
  changeEmail: 'Other address',
  errors: {
    sendCode: 'Could not send the code.',
    invalidOrExpiredCode: 'This code is wrong or has expired.',
    verifyCode: 'Could not verify the code.',
    hostedServiceUnreachable: 'acpc is not reachable right now',
  },
} as const
