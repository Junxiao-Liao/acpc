const MAKERS = ['anthropic/claude', 'deepseek/chat', 'google/gemini', 'meta/llama', 'qwen/coder']

const OPENROUTER = MAKERS.flatMap((maker) =>
  ['small', 'medium', 'large'].flatMap((size) => [
    `openrouter/${maker}-${size}`,
    `openrouter/${maker}-${size}:free`,
  ]),
)

const provider = (id: string, name: string, has_key: boolean, is_shared: boolean) => ({
  id,
  name,
  key_page: `https://${id}.example.test/keys`,
  has_key,
  is_shared,
})

const signIn = (id: string, name: string, more: object = {}) => ({
  id,
  name,
  is_signed_in: false,
  is_shared: false,
  takes_answer: id === 'google',
  ...more,
})

const harness = (id: string, name: string, more: object) => ({
  id,
  name,
  providers: ['openrouter'],
  sign_ins: [],
  is_on: true,
  memory_mb: 256,
  fits: true,
  version: '1.4.0',
  newest_version: '1.4.0',
  work: null,
  failure: null,
  rules: [],
  models: [],
  ...more,
})

const FREE = OPENROUTER.map((id) => ({ id, is_offered: id.endsWith(':free') }))
const ALL = OPENROUTER.map((id) => ({ id, is_offered: true }))

export const MY_MODELS = {
  providers: [
    provider('anthropic', 'Anthropic', false, false),
    provider('gemini', 'Google Gemini', false, true),
    provider('openai', 'OpenAI', false, false),
    provider('openrouter', 'OpenRouter', true, true),
  ],
  harnesses: [
    harness('agy', 'Antigravity', { sign_ins: [signIn('google', 'Google')] }),
    harness('lh', 'lh', {
      rules: ['openrouter/anthropic/claude-large', 'openrouter/*:free'],
      models: FREE,
    }),
    harness('opencode', 'OpenCode', {
      models: ALL,
      sign_ins: [signIn('chatgpt', 'ChatGPT', { is_signed_in: true })],
    }),
  ],
}

export const SHARED_MODELS = {
  providers: [
    provider('anthropic', 'Anthropic', false, false),
    provider('gemini', 'Google Gemini', true, true),
    provider('openai', 'OpenAI', false, false),
    provider('openrouter', 'OpenRouter', true, true),
  ],
  harnesses: [
    harness('agy', 'Antigravity', { work: 'downloading', sign_ins: [signIn('google', 'Google')] }),
    harness('lh', 'lh', {
      rules: ['openrouter/*:free'],
      models: FREE,
      newest_version: '1.5.0',
    }),
    harness('opencode', 'OpenCode', { is_on: false, fits: false, memory_mb: 768 }),
  ],
}

export const WAITING_SIGN_IN = {
  state: 'awaiting_user',
  url: 'https://accounts.example.test/start?state=1',
  message: 'Then paste the code',
}

export const DEVICE_SIGN_IN = {
  state: 'awaiting_user',
  url: 'https://auth.example.test/device',
  code: 'ABCD-1234',
  message: 'Enter code: ABCD-1234',
}
