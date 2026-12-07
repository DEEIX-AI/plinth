# Privacy and feedback

[简体中文](privacy.zh-CN.md)

Plinth opens your existing folders. Your notes remain ordinary Markdown files on disk. The app also
keeps settings, recent files, recovery copies and crash logs locally.

## When Plinth connects to the network

- Installed builds with an update source check it for releases. You can turn automatic checks off in Settings, or set `"update": {"autoCheck": false}` in your user configuration.
- Markdown previews load remote images by default. The image host receives a request when the image is downloaded. Set `"markdown": {"remoteImages": false}` in your user configuration to disable these downloads.
- Opening an external link, importing an article, or choosing a remote Git or SSH operation can contact the relevant service. In-app release notes are bundled with the app and can be read offline.

Merge these keys into your existing `config.json` so your other settings are preserved. Its usual
location is `~/Library/Application Support/plinth` on macOS, `%APPDATA%\plinth` on Windows, or
`~/.config/plinth` on Linux (`$XDG_CONFIG_HOME/plinth` if set). The Windows portable ZIP keeps it in
the `data` folder beside the executable.

## Reporting a problem

Use [GitHub Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) for public feedback. Include the
Plinth version from Settings → About, operating system, installer type and steps that reproduce the
problem. Use a small synthetic example when possible. Before attaching screenshots or excerpts,
remove usernames, paths, hostnames, credentials, document contents and terminal output that reveals
private information. A crash log is local and may contain details from the error message.

For security reports, follow the [private reporting instructions](../.github/SECURITY.md).
