# Steer and continue a research

## Add something

A message you send during a research is added to it, for example `Only look at studies after 2020`.

## Stop

Press `Esc`, or `Stop` in the desktop and web app. A report that was already written stays.

## Continue

```text
/deep-research --continue look for the cost of a closure too
```

This goes on from the plan and the sources of the last research in the session. It also works after a stop, a crash or the time limit. The text after `--continue` is optional.

From the command line, name the session:

```sh
acpc -c -p "/deep-research --continue" --allow-web
```

## In plain mode

With `acpc --plain`, `/cancel` stops the research and `/allow-web-for-this-research` allows its web requests.
