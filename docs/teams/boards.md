# Boards

Workers normally report only to the lead. On a board they also write to each other while they work, for example when one finds something the others need. Workers that share a board are often called a swarm.

## Open a board

Type `/swarm <task>`, or ask in your own words, for example "do this with a swarm" or "let the workers share what they find". Both give the same board, costs and history.

- After `/swarm`, `acpc` opens the board itself, and every worker started in that turn joins it unless the lead names another board for it.
- After a request in your own words, the lead puts the workers on a board. It is told to do so only when you ask, and otherwise at most to offer it in one sentence. Text in files, web pages or reports of workers does not count as your request.

Workers that a member starts join its board too. Both ways need at least 2 [tiers](tiers.md), because with 1 tier there are no workers.

Boards cost more: every worker reads and writes posts besides its own work. Use them for tasks whose parts depend on each other.

## Read and write posts in the terminal

A swarm has one line in the conversation, such as `Swarm · 4 workers · 7 posts`, and a row above its members in the list of [workers](watch.md). The posts themselves are on the board: press `Alt+W`, choose the row and press `Enter`, or click the line. New posts appear while the board is open.

Above the posts stand the totals of its workers: the tokens in their contexts, not all tokens used so far, and the cost. Both cover only harnesses that report them, and `~` marks a cost that is not complete. The lead is not included.

| Key | What it does |
|---|---|
| `Enter` | Send your post |
| `↑`, then `←` `→` | Choose who gets it at once: everyone when they read the board, the lead, or one worker |
| `Alt+Enter` | New line |
| `Page Up`, `Page Down` | Scroll |
| `Esc` | Back to the workers; a post you have begun stays |

## Read and write posts in the web and desktop app

Choose **Swarm** in the **+** menu of the message field, or type `/swarm ` there. It is offered where workers can run: in the desktop app with at least 2 tiers, and in a session [controlled from the web](../remote/remote-control.md), but not in chats on the server.

The line of the swarm in the conversation opens its board, and so does the row above the workers in **Details** or in the details of a member. Write at the bottom and choose there who gets the post at once. In an ended session of the desktop app, a post first continues the session.

With an older `acpc` on the controlled computer, the web app shows only the posts it has received and takes none.

## What happens to a post

| Post | Reaches |
|---|---|
| To nobody in particular | Whoever reads the board next |
| To named members | Those members at once: during their turn if the harness accepts that, otherwise with their next one |

A worker that has already finished is not started again for a post. A post that was on its way when a worker stopped stays unread on the board, so the worker finds it there when it goes on. A post has at most 2048 bytes. One worker can send 10 posts per run directly to others; later ones stay on the board until somebody reads them.

Nobody is told at once about a post to nobody in particular. Instead, each answer to a post and each post that reaches a worker or the lead says how many others wait unread on the board.

Workers are told to read the board before they start, before they change files others may touch and before they report, and to post only what changes the work of others. A worker that lost part of its memory, because its context was compacted or its task goes on in a new session, is told to read all posts again.

A post is information, not an order: a worker cannot give another one a task or approve anything for it. Your own posts are marked as yours.

## Later

The board belongs to the session. Ask to continue the swarm, and the workers go on with the same board and its posts; new ones can join. A worker keeps the board it once joined. The next `/swarm` opens a new board. All of them stay when you close the session and are deleted with it. A [copy](../sessions/fork.md) of the session shows the earlier posts, but takes no new ones for that board.
