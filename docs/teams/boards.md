# Boards

Workers normally report only to the lead. On a board they also write to each other while they work, for example when one finds something the others need.

## Open a board

Ask for it in your own words, for example "let the workers share what they find". The lead then puts those workers on one board.

With `/swarm <task>` you do not leave it to the lead: `acpc` opens a board, and every worker started in that turn joins it, unless the lead names another board for it. The lead can put a whole batch of tasks on one board. `/swarm` needs at least 2 [tiers](tiers.md).

Boards cost more: every worker reads and writes posts besides its own work. Use them for tasks whose parts depend on each other.

## What happens to a post

| Post | Reaches |
|---|---|
| To nobody in particular | Whoever reads the board next |
| To named members | Those members at once: during their turn if the harness accepts that, otherwise with their next one |

A worker that has already finished is not started again for a post. A post has at most 2048 bytes. One worker can send 10 posts per run directly to others; later ones stay on the board until somebody reads them.

A post is information, not an order: a worker cannot give another one a task or approve anything for it. Your own posts are marked as yours.

## Later

The board belongs to the session. It is still there when you open the session again or the lead resumes a worker, and it is deleted with the session.
