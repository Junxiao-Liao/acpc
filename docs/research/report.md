# The report

## Read it

In the terminal, press `Enter` with an empty message box. You can switch between the report, the sources and the activity. In the desktop and web app, choose `Open report`.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/report-light.webp">
  <img src="../images/report-dark.webp" alt="A report with its sources">
</picture>

There you can copy it, download it as Markdown and print it. The report also belongs to the session: `/copy` and `/export` contain it, and you can ask the agent about it in your next message.

## Citations

A number after a statement leads to the source and the passage it is based on.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/citation-light.webp">
  <img src="../images/citation-dark.webp" alt="A citation that its source does not support">
</picture>

A second agent compares each statement with its passage, if possible from another harness or model.

| Mark | Meaning |
|---|---|
| `[1]` | The passage says this |
| `[1?]` | Not checked |
| `[1!]` | The passage does not say this, or not in the quoted words |

If nothing could be checked, there are no marks and a line at the top says so.

## What a check means

A check says that the passage supports the statement. It does not say that the passage is right.

`acpc` does not read pages itself. If a harness shows the text of a page, `acpc` looks for the passage in it. Otherwise it only knows that the page was opened. Harnesses that show neither, such as Antigravity, give reports without checked citations.

## Before you see it

`acpc` returns a draft to the lead if it cites an unknown passage, quotes words that are not in the passage or contains its own links. Statements without support go back once.
