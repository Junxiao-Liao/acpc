# Start a research

Deep research answers a question from the web. The lead plans smaller questions, workers search and read, and the lead writes one report with sources.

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

It is available for sessions that run on a computer. Chats on a server cannot use it, because they have no access to the web.

## From the command line

```sh
acpc -p "/deep-research What did cities measure after closing school streets?" --allow-web > report.md
```

The report goes to the standard output and the progress to the error output. The exit code is 0 if there is a report and nobody stopped the run.

## Who searches

With 1 tier, the workers use the harness of the lead. With more tiers, they use your worker [candidates](../teams/candidates.md). The harnesses read the web with their own tools. No agent may edit files during a research.

## Approvals

In a mode that asks, the first web request has one more answer: `Allow web reading for this research`. It covers public pages for all agents of this run.
