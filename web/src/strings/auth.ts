export const AUTH_STRINGS = {
  signIn: 'Sign in to acpc',
  checkEmail: 'Check your email',
  codeSentTo: (email: string) => `The code went to ${email}`,
  emailAddress: 'Email address',
  sendCode: 'Send code',
  verificationCode: 'Verification code',
  resendCode: 'Send again',
  resendIn: (seconds: number) =>
    seconds > 90 ? `Send again in ${Math.ceil(seconds / 60)} min` : `Send again in ${seconds}s`,
  changeEmail: 'Other address',
  errors: {
    sendCode: 'Could not send the code.',
    invalidOrExpiredCode: 'This code is wrong or has expired.',
    verifyCode: 'Could not verify the code.',
    tryAgainIn: (seconds: number) => `Try again in ${seconds} s`,
    hostedServiceUnreachable: 'acpc is not reachable right now',
  },
} as const
