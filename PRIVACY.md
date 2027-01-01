# Privacy policy

This policy covers Yado Notch, the app for Windows and macOS published at
[github.com/odaynoman/Yado](https://github.com/odaynoman/Yado).
Last updated: 2 January 2027.

**In short:** Yado Notch keeps what it needs on your own computer and sends none of it to us or
to anyone else. There is no account, no telemetry, no advertising and no analytics.

## What is kept on your computer

| What | Why | How long |
|---|---|---|
| Things you copy: text, links, colors, images, and the paths of copied files | Clipboard history | The newest 300, of which up to 20 images. Pinned items stay until you remove them |
| Tasks and notes | To show them to you | Until you delete them |
| The paths of files on the file shelf. The files themselves stay where they are and are not copied | File shelf | Until you remove them |
| The names of apps you switch to, with their window titles, and the paths of files saved in the folders being watched | The activity chart in Settings | 60 days, then only the number per day |
| The last 30 alerts, your settings, and app icons | To run the app | Until replaced or deleted |

Content that another app marks as private, as password managers do, is not recorded in the
clipboard history.

## What is only read

- **Media controls:** the title, artist and cover of what is playing, from Windows.
- **Coding agents:** if you use tools such as Claude Code or Codex, the app reads the files they
  keep on your computer to show session names, status, token counts and plan limits. It does not
  read sign-in tokens or passwords, and does not keep conversation text.
- **Connect Claude Code**, off unless you turn it on: the app keeps the latest plan limits and a
  copy of Claude Code's settings file from before the change. A permission request is stored only
  until it is answered.

## What is sent

Nothing. Yado Notch has no code that sends your data over the network. Links you click, such as
**Report a problem**, open in your browser, and that website's own policy applies there.

The interface is drawn by Microsoft Edge WebView2, a part of Windows. Microsoft provides and
updates it under [its own privacy statement](https://privacy.microsoft.com/privacystatement).

The [online preview](https://odaynoman.github.io/Yado/) runs in your browser with sample data.
What you type or drop there stays in your browser. It is hosted by GitHub Pages, and
[GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)
covers the visit itself.

## Where it is kept, and how to delete it

On Windows, in these two folders of your user account:

- `%APPDATA%\com.yado.notch`
- `%LOCALAPPDATA%\com.yado.notch`

They are protected by your Windows account like your other files. The app does not encrypt them
separately, so anyone who can use your account can read them.

You can delete clipboard items, tasks, notes and shelf items in the app, and choose which apps and
folders count as activity in **Settings**. To delete everything, tick **Delete the application
data** when you uninstall, or delete both folders after closing the app.

## Changes and contact

If this policy changes, this page is updated, and its
[history](https://github.com/odaynoman/Yado/commits/main/PRIVACY.md) shows what changed. Nothing
will ever be sent from your computer without asking you first.

Questions: open an [issue](https://github.com/odaynoman/Yado/issues). Issues are public, so please
leave out anything private.
