const SWARM_COMMAND = /^\/swarm\s+/i

export function taskOfSwarm(text: string): string | null {
  const command = SWARM_COMMAND.exec(text)
  return command === null ? null : text.slice(command[0].length)
}

export const swarmPrompt = (task: string): string =>
  taskOfSwarm(task) === null ? `/swarm ${task}` : task
