# Start a research

Deep research answers a question from the web with one report. An agent plans smaller questions, searches, reads and writes; a fresh agent then checks every citation. With more than 1 tier, workers search in parallel.

## In the terminal

```text
/deep-research What did cities measure after closing streets in front of schools?
```

`--deep` before the question searches [longer](limits.md).

## In the desktop and web app

Choose `Deep research` in the `+` menu, then `Standard` or `Deep`.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/research-light.webp">
  <img src="../images/research-dark.webp" alt="A research that is running">
</picture>

It is available for sessions on a computer and for chats on the server. On a server one agent does the work, and saved chats research one after another so that they do not fill its memory.

## From the command line

```sh
acpc -p "/deep-research What did cities measure after closing school streets?" --allow-web > report.md
```

The report goes to the standard output and the progress to the error output. The exit code is 0 if there is a report and nobody stopped the run.

## Who searches

With 1 tier, one agent does all of it with the harness of the session, which needs the fewest tokens. With more tiers, your worker [candidates](../teams/candidates.md) search several questions at once and also check the citations. The harnesses read the web with their own tools. No agent may edit files during a research.

## Approvals

In a mode that asks, the first web request has one more answer: `Allow web reading for this research`. It covers public pages for all agents of this run.
