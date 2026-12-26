const SHELL =
  /^(?:\S*[\\/])?(?:(?:ba|z|da)?sh(?:\.exe)?(?: -[a-z]+| --[a-z-]+)*? -[a-z]*c|(?:pwsh|powershell)(?:\.exe)?(?: -(?:NoProfile|NoLogo|NonInteractive))* -(?:Command|c)|cmd(?:\.exe)?(?: \/[ds])* \/c)\s+(?<script>[\s\S]+)$/i
const SINGLE_QUOTED = /^'((?:[^']|'\\'')*)'$/
const DOUBLE_QUOTED = /^"((?:[^"\\]|\\[\s\S])*)"$/

function unquoted(script: string): string | undefined {
  const single = SINGLE_QUOTED.exec(script)
  if (single !== null) return single[1].replaceAll(`'\\''`, "'")
  const double = DOUBLE_QUOTED.exec(script)
  if (double !== null) return double[1].replace(/\\(["\\$`])/g, '$1')
  return /^['"]/.test(script) ? undefined : script
}

export function withoutShell(command: string): string {
  const script = SHELL.exec(command.trim())?.groups?.script
  return (script === undefined ? undefined : unquoted(script.trim())) ?? command
}
