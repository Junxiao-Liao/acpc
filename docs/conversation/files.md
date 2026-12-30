# Files and long texts

## Mention a file

Type `@` and a part of the name, then choose the file.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/files-light.webp">
  <img src="../images/files-dark.webp" alt="Choosing a file after typing @">
</picture>

This inserts the path, for example `@src/parser.rs`. The content is not copied into your message; the agent opens the file itself.

Hidden files and files that git ignores are found too, but come later in the list. In very large folders only the first 500,000 files are searched.

This works in the terminal, in the desktop app, and in the web app for sessions on a computer whose `acpc` is connected.

## Paste a long text

In the terminal, a pasted text of more than 10 lines or 1,000 characters is shown as one element, such as `[Pasted 42 lines]`. The cursor steps over it, one press of `Backspace` removes it, and the agent receives the whole text.

## Other folders

An agent works in the folder of the session. To give all sessions one more folder:

```sh
acpc config add-dir ~/shared-library
```

`acpc config remove-dir <folder>` removes one extra folder, and `acpc config clear-dirs` removes all of them again. Not every harness can use them; the session says so if yours cannot.
