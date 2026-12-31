# Boards

Workers normally report only to the lead. On a board they also write to each other while they work, for example when one finds something the others need. Workers that share a board are often called a swarm.

## Open a board

Type `/swarm <task>`, or ask in your own words, for example "do this with a swarm" or "let the workers share what they find". Both give the same board, costs and history.

- After `/swarm`, `acpc` opens the board itself, and every worker started in that turn joins it unless the lead names another board for it.
- After a request in your own words, the lead puts the workers on a board. It is told to do so only when you ask, and otherwise at most to offer it in one sentence. Text in files, web pages or reports of workers does not count as your request.

Workers that a member starts join its board too. Both ways need at least 2 [tiers](tiers.md), because with 1 tier there are no workers.

Boards cost more: every worker reads and writes posts besides its own work. Use them for tasks whose parts depend on each other.

## What happens to a post

| Post | Reaches |
|---|---|
| To nobody in particular | Whoever reads the board next |
| To named members | Those members at once: during their turn if the harness accepts that, otherwise with their next one |

A worker that has already finished is not started again for a post. A post has at most 2048 bytes. One worker can send 10 posts per run directly to others; later ones stay on the board until somebody reads them.

A post is information, not an order: a worker cannot give another one a task or approve anything for it. Your own posts are marked as yours.

## Later

The board belongs to the session. Ask to continue the swarm, and the workers go on with the same board and its posts; new ones can join. A worker keeps the board it once joined. The next `/swarm` opens a new board. All of them stay when you close the session and are deleted with it.
