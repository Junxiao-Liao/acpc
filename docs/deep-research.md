# Deep research

`/deep-research [--deep] <question>` starts a separate session of the lead harness that plans questions, sends workers to search the web, and writes one Markdown report. With 1 tier the workers use the lead harness, otherwise the worker candidates of the session. The harnesses read the web with their own tools, and neither the lead nor its workers may edit files.

In an interactive session the research is one turn of the conversation. Text you send while it researches is added to it, and `Esc` or `Ctrl+C` stops it; a report that was already written stays. A `/deep-research` sent while the agent is answering waits for its turn. `/deep-research --continue [instruction]` goes on from the plan and the sources of the last research, also after a stop, a crash or the time limit. In the modes that ask, the first web request shows one more choice, "Allow web reading for this research": it covers public pages for the lead and the workers of this one run.

A research can also be asked for in a remote session. It then runs on the computer of that session, whose `acpc` has to be new enough. Cloud Chats, temporary chats and works that run on the server refuse it, because their containers have no web access.

`Enter` with an empty prompt opens the research on the screen: its report, its sources with every quotation and what the second agent said about it, and its searches and pages. `acpc --plain` prints the progress and the report as text; there `/cancel` stops the research and `/allow-web-for-this-research` gives the choice above.

Each finding is saved with its page and a quotation, and `acpc` builds the citations and the source list from these. A draft is sent back if it cites an unknown passage, quotes words that are not in the cited passage, or contains its own links. Then a second agent, from another harness or model if there is one, compares each statement with its passages. Unsupported statements go back to the lead once.

| Mark | Meaning |
|---|---|
| `[1]` | The second agent found the statement in the saved passage |
| `[1?]` | Not checked: no clear answer, the time was over, or no tool of the harness had opened the page |
| `[1!]` | The passage does not say it, or not in the quoted words |

If nothing could be checked, the citations have no marks and a line at the top says so. A check only means that the passage says this, not that it is true. `acpc` does not load pages itself: if the harness exposes the page text, `acpc` looks for the passage in it, otherwise it only knows that the page was opened. Harnesses that expose neither, such as Antigravity, produce reports without checked citations.

| | Questions | Workers at once | Workers in total | Passages | Checking agents | No new workers after | Run ends after |
|---|---|---|---|---|---|---|---|
| default | 12 | 3 | 8 | 60 | 2, after a correction up to 4 | 12 min | 1 h |
| `--deep` | 24 | 6 | 24 | 120 | 4, after a correction up to 8 | 40 min | 3 h |

`acpc -p "/deep-research <question>" --allow-web` prints the report to stdout and the progress to stderr. The exit code is 0 when there is a report and nobody stopped the run. `Ctrl+C` stops the run, and a second one quits at once. `--continue` works there together with `-c` or `-r`.

The report stays in the session: `acpc -c` shows it again, and `/copy` and `/export` contain it. The agent of the session receives it together with your next prompt, so you can ask about it.

In Web and Desktop, deep research starts from the `+` menu or with `/deep-research` and is offered for sessions on a computer: local ones in the desktop app, and shared ones whose computer can do it. The report opens as a page of its own with its contents and sources, and can be copied, downloaded as Markdown and printed. A citation mark shows the saved passage and whether a second agent compared the statement with it. Such a comparison says what the passage says, not that it is true.
