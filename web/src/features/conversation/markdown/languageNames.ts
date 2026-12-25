import { STRINGS } from '../../../strings'

const NAMES: Readonly<Record<string, string>> = STRINGS.chat.markdown.languages

export function languageName(language: string): string {
  if (language === '') return STRINGS.chat.markdown.code
  return NAMES[language.toLowerCase()] ?? language
}
